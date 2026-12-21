//! Live, read-only sampling for the Resources and Performance views. Native
//! counters only: no child process, so a two second refresh stays cheap.
mod trace;
use std::{collections::{HashMap, VecDeque}, mem::{size_of, zeroed}, time::Instant};
use windows_sys::Win32::{
    Foundation::{CloseHandle, FILETIME},
    NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2},
    System::{
        ProcessStatus::{GetPerformanceInfo, K32GetProcessMemoryInfo, PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS},
        SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
        Threading::{GetProcessIoCounters, GetProcessTimes, GetSystemTimes, OpenProcess, IO_COUNTERS, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

pub const HISTORY: usize = 60;
const LOG_LIMIT: usize = 1800;
#[derive(Default)]
pub struct PerformanceLog(VecDeque<(u128, Totals, bool)>);
impl PerformanceLog {
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    fn record(&mut self, time: u128, totals: Totals, network_valid: bool) {
        if self.0.len() == LOG_LIMIT { self.0.pop_front(); }
        self.0.push_back((time, totals, network_valid));
    }

    pub fn csv(&self) -> Option<Vec<u8>> {
        use std::fmt::Write;
        if self.0.is_empty() { return None }
        let mut out = String::from("unix_ms,cpu_percent,memory_percent,used_bytes,total_bytes,committed_bytes,processes,threads,handles,received_Bps,sent_Bps\r\n");
        for (ms, t, valid) in &self.0 {
            let network = if *valid { format!("{:.2},{:.2}", t.received, t.sent) } else { ",".into() };
            let _ = write!(out, "{ms},{:.3},{:.3},{},{},{},{},{},{},{network}\r\n",
                t.cpu, t.memory, t.used, t.total, t.commit, t.processes, t.threads, t.handles);
        }
        Some(out.into_bytes())
    }
}

#[derive(Clone, Copy, Default)]
struct Usage { created: u64, cpu: u64, io: u64 }

pub struct Process { pub pid: u32, pub name: String, pub cpu: Option<f64>, pub memory: u64, pub io: Option<f64>, pub disk: Option<f64>, pub net: Option<f64> }

#[derive(Clone, Copy, Default)]
pub struct Totals {
    pub cpu: f64,
    pub memory: f64,
    pub used: u64,
    pub total: u64,
    pub commit: u64,
    pub processes: u32,
    pub threads: u32,
    pub handles: u32,
    pub received: f64,
    pub sent: f64,
}

#[derive(Default)]
pub struct Monitor {
    pub log: PerformanceLog,
    session: Option<trace::Session>,
    previous: HashMap<u32, Usage>,
    system: Option<(u64, u64)>,
    network: Option<(u64, u64)>,
    at: Option<Instant>,
    pub processes: Vec<Process>,
    pub totals: Totals,
    /// CPU and memory percentages, newest last.
    pub history: Vec<(f32, f32)>,
}

fn ticks(t: FILETIME) -> u64 { (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime) }

/// Share of all processors used between two readings, 0..=100.
fn percent(busy: u64, total: u64) -> f64 {
    if total == 0 { 0.0 } else { (busy as f64 * 100.0 / total as f64).clamp(0.0, 100.0) }
}

/// A counter that went backwards (reset, removed adapter) is not a rate.
fn rate(now: u64, before: u64, seconds: f64) -> f64 {
    if seconds <= 0.0 { 0.0 } else { now.saturating_sub(before) as f64 / seconds }
}

fn process_usage(pid: u32) -> Option<(Usage, u64)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return None }
        let (mut created, mut exited, mut kernel, mut user) = (zeroed(), zeroed(), zeroed(), zeroed());
        let times = GetProcessTimes(h, &mut created, &mut exited, &mut kernel, &mut user) != 0;
        let mut io: IO_COUNTERS = zeroed();
        let io_ok = GetProcessIoCounters(h, &mut io) != 0;
        let mut mem: PROCESS_MEMORY_COUNTERS = zeroed();
        mem.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mem_ok = K32GetProcessMemoryInfo(h, &mut mem, mem.cb) != 0;
        CloseHandle(h);
        times.then(|| (
            Usage {
                created: ticks(created),
                cpu: ticks(kernel) + ticks(user),
                io: if io_ok { io.ReadTransferCount.saturating_add(io.WriteTransferCount) } else { 0 },
            },
            if mem_ok { mem.WorkingSetSize as u64 } else { 0 },
        ))
    }
}

/// (idle, total) in 100 ns ticks over every processor.
fn system_times() -> Option<(u64, u64)> {
    unsafe {
        let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
        // Kernel time already includes idle time.
        (GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0).then(|| (ticks(idle), ticks(kernel) + ticks(user)))
    }
}

/// Bytes received and sent by physical adapters, so tunnels are not counted twice.
fn network_bytes() -> Option<(u64, u64)> {
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table) != 0 || table.is_null() { return None }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        // Bit 0 of the flags is HardwareInterface.
        let sum = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & 1 != 0)
            .fold((0u64, 0u64), |a, r| (a.0.saturating_add(r.InOctets), a.1.saturating_add(r.OutOctets)));
        FreeMibTable(table.cast());
        Some(sum)
    }
}

impl Monitor {
    /// Forget old readings, so a pause does not show up as one long average.
    pub fn restart(&mut self) {
        let log = std::mem::take(&mut self.log);
        *self = Self { log, ..Self::default() };
    }

    pub fn stop_trace(&mut self) { self.session=None; }
    pub fn start_trace(&mut self)->bool {
        self.session=trace::Session::start();
        self.session.is_some()
    }
    pub fn sample(&mut self) {
        let seconds = self.at.map_or(0.0, |t| t.elapsed().as_secs_f64());
        self.at = Some(Instant::now());

        self.totals = Totals::default();
        let system = system_times();
        let elapsed = match (system, self.system) {
            (Some(now), Some(before)) => {
                let total = now.1.saturating_sub(before.1);
                self.totals.cpu = percent(total.saturating_sub(now.0.saturating_sub(before.0)), total);
                total
            }
            _ => 0,
        };
        self.system = system;

        let rates=self.session.as_mut().and_then(trace::Session::sample);
        let mut next = HashMap::new();
        self.processes = winrust_common::proc::list().into_iter().map(|(pid, name)| {
            let mut row = Process { pid, name, cpu: None, memory: 0, io: None, disk: None, net: None };
            if let Some((usage, memory)) = process_usage(pid) {
                row.memory = memory;
                // A reused process id has another creation time: no rate for it yet.
                if let Some(before) = self.previous.get(&pid).filter(|b| b.created == usage.created) {
                    if elapsed > 0 {
                        row.cpu = Some(percent(usage.cpu.saturating_sub(before.cpu), elapsed));
                        row.io = Some(rate(usage.io, before.io, seconds));
                        if let Some((disk,network))=&rates {
                            row.disk=disk.as_ref().map(|m|rate(m.get(&pid).copied().unwrap_or(0),0,seconds));
                            row.net=Some(rate(network.get(&pid).copied().unwrap_or(0),0,seconds));
                        }
                    }
                }
                next.insert(pid, usage);
            }
            row
        }).collect();
        self.previous = next;
        self.processes.sort_by(|a, b| b.cpu.unwrap_or(0.0).total_cmp(&a.cpu.unwrap_or(0.0)).then(b.memory.cmp(&a.memory)));

        unsafe {
            let mut m: MEMORYSTATUSEX = zeroed();
            m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut m) != 0 {
                self.totals.total = m.ullTotalPhys;
                self.totals.used = m.ullTotalPhys.saturating_sub(m.ullAvailPhys);
                self.totals.memory = f64::from(m.dwMemoryLoad);
                self.totals.commit = m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile);
            }
            let mut p: PERFORMANCE_INFORMATION = zeroed();
            p.cb = size_of::<PERFORMANCE_INFORMATION>() as u32;
            if GetPerformanceInfo(&mut p, p.cb) != 0 {
                self.totals.processes = p.ProcessCount;
                self.totals.threads = p.ThreadCount;
                self.totals.handles = p.HandleCount;
            }
        }

        let network = network_bytes();
        if let (Some(now), Some(before)) = (network, self.network) {
            self.totals.received = rate(now.0, before.0, seconds);
            self.totals.sent = rate(now.1, before.1, seconds);
        }
        let valid = matches!((network, self.network), (Some(a), Some(b)) if a.0 >= b.0 && a.1 >= b.1 && seconds > 0.0);
        self.network = network;

        if elapsed > 0 {
            if let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                self.log.record(now.as_millis(), self.totals, valid);
            }
            self.history.push((self.totals.cpu as f32, self.totals.memory as f32));
            if self.history.len() > HISTORY { self.history.remove(0); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rolling_csv_survives_restart_and_marks_unavailable_network() {
        let mut m = Monitor::default();
        assert!(m.log.csv().is_none());
        for i in 0..=LOG_LIMIT {
            m.log.record(i as u128, Totals { cpu: 12.5, received: 23.0, ..Totals::default() }, i != 1);
        }
        m.restart();
        let csv = String::from_utf8(m.log.csv().unwrap()).unwrap();
        assert_eq!(csv.lines().count(), LOG_LIMIT+1);
        assert!(csv.lines().all(|s| s.split(',').count()==11));
        let first=csv.lines().nth(1).unwrap();
        assert!(first.starts_with("1,12.500,") && first.ends_with(",,"));
        assert!(csv.lines().last().unwrap().ends_with(",23.00,0.00"));
    }
    #[test]
    fn rates_are_bounded() {
        assert_eq!(percent(1, 0), 0.0);
        assert_eq!(percent(50, 100), 50.0);
        assert_eq!(percent(200, 100), 100.0);
        assert_eq!(rate(10, 20, 2.0), 0.0);
        assert_eq!(rate(30, 10, 2.0), 10.0);
        assert_eq!(rate(30, 10, 0.0), 0.0);
    }
    #[test]
    fn second_sample_reports_this_process() {
        let mut m = Monitor::default();
        m.sample();
        assert!(m.history.is_empty());
        std::thread::sleep(std::time::Duration::from_millis(300));
        m.sample();
        let me = m.processes.iter().find(|p| p.pid == std::process::id()).expect("this process");
        assert!(me.memory > 0 && me.cpu.is_some() && me.io.is_some());
        assert!(m.totals.total >= m.totals.used && m.totals.processes > 0);
        assert_eq!(m.history.len(), 1);
    }
}
