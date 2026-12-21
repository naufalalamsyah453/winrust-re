//! A private real-time ETW consumer for Resources. Only byte counts and
//! process/thread IDs survive the callback. No filenames, endpoints or logs.
use std::{collections::HashMap, ptr::null, sync::Mutex, thread::JoinHandle};
use windows_sys::{core::GUID, Win32::{
    Foundation::{CloseHandle,INVALID_HANDLE_VALUE},
    System::Diagnostics::{Etw::*,ToolHelp::*},
}};
use winrust_common::wide;

type Counts = HashMap<u32,u64>;
#[derive(Default)]
struct Interval { network: Counts, disk_threads: Counts }
static COUNTS: Mutex<Option<Interval>> = Mutex::new(None);

const DISK: u32 = 0x3d6fa8d4;
const TCP: u32 = 0x9a280ac0;
const UDP: u32 = 0xbf3a50c5;

fn word(data:&[u8], offset:usize)->Option<u32> {
    Some(u32::from_le_bytes(data.get(offset..offset+4)?.try_into().ok()?))
}

// Classic DiskIo_TypeGroup1 has two pointer-sized fields after ByteOffset,
// then a 64-bit response time and the issuing thread ID. The completing
// process in the event header isn't necessarily the one that issued the I/O.
fn decode(provider:u32,opcode:u8,wide_kernel:bool,data:&[u8])->Option<(bool,u32,u32)> {
    match (provider,opcode) {
        (DISK,10|11)=>Some((true,word(data,if wide_kernel {48} else {40})?,word(data,8)?)),
        (TCP|UDP,10|11|26|27)=>Some((false,word(data,0)?,word(data,4)?)),
        _=>None,
    }
}

unsafe extern "system" fn event(record:*mut EVENT_RECORD) {
    let r=unsafe{&*record};
    if r.UserData.is_null() || r.UserDataLength<8 {return}
    let h=&r.EventHeader;
    let payload=unsafe{std::slice::from_raw_parts(r.UserData.cast::<u8>(),r.UserDataLength as usize)};
    if h.EventDescriptor.Version < 2 { return }
    let Some((disk,id,bytes))=decode(h.ProviderId.data1,h.EventDescriptor.Opcode,
        h.Flags & 0x40 != 0,payload) else{return};
    if id==0 || id==u32::MAX {return}
    if let Ok(mut guard)=COUNTS.lock() {
        let Some(buf)=guard.as_mut() else{return};
        let map=if disk {&mut buf.disk_threads} else {&mut buf.network};
        if map.len()<65536 {
            let n=map.entry(id).or_default();
            *n=n.saturating_add(u64::from(bytes));
        }
    }
}

fn threads()->Option<HashMap<u32,u32>> {
    unsafe {
        let h=CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD,0);
        if h==INVALID_HANDLE_VALUE {return None}
        let mut result=HashMap::new();
        let mut row:THREADENTRY32=std::mem::zeroed();
        row.dwSize=std::mem::size_of::<THREADENTRY32>() as u32;
        let mut ok=Thread32First(h,&mut row);
        while ok!=0 {
            result.insert(row.th32ThreadID,row.th32OwnerProcessID);
            row.dwSize=std::mem::size_of::<THREADENTRY32>() as u32;
            ok=Thread32Next(h,&mut row);
        }
        CloseHandle(h);
        (!result.is_empty()).then_some(result)
    }
}

pub(super) struct Session {
    handle:u64,
    consumer:Option<JoinHandle<()>>,
    props:Vec<u64>,
    owners:Option<HashMap<u32,u32>>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let stopped=unsafe {ControlTraceW(CONTROLTRACE_HANDLE{Value:self.handle},null(),
            self.props.as_mut_ptr().cast(),EVENT_TRACE_CONTROL_STOP)}==0;
        if stopped {
            if let Some(t)=self.consumer.take() {let _=t.join();}
        }
        if let Ok(mut slot)=COUNTS.lock(){*slot=None;}
    }
}

impl Session {
    pub(super) fn start()->Option<Self> {
        if !winrust_common::proc::elevated(){return None}
        let pid=std::process::id();
        let mut name=wide(&format!("WinRust-Resources-{pid}"));
        let header=std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
        let size=header+name.len()*2;
        let mut props=vec![0u64;size.div_ceil(8)];
        unsafe {
            let p=props.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>();
            (*p).Wnode.BufferSize=size as u32;
            (*p).Wnode.Flags=WNODE_FLAG_TRACED_GUID;
            (*p).Wnode.ClientContext=1;
            (*p).Wnode.Guid=GUID{data1:0x73284ac9,data2:0xa31f,data3:0x45bf,
                data4:[0x94,0x15,0xf0,0xae,(pid>>24) as u8,(pid>>16) as u8,(pid>>8) as u8,pid as u8]};
            (*p).LoggerNameOffset=header as u32;
            (*p).LogFileMode=EVENT_TRACE_REAL_TIME_MODE|EVENT_TRACE_SYSTEM_LOGGER_MODE;
            (*p).EnableFlags=EVENT_TRACE_FLAG_DISK_IO|EVENT_TRACE_FLAG_NETWORK_TCPIP;
            (*p).FlushTimer=1;
            let mut handle=CONTROLTRACE_HANDLE{Value:0};
            if StartTraceW(&mut handle,name.as_ptr(),p)!=0 {return None}
            let mut session=Self{handle:handle.Value,consumer:None,props,owners:threads()};
            *COUNTS.lock().ok()?=Some(Interval::default());
            let (tx,rx)=std::sync::mpsc::channel();
            session.consumer=Some(std::thread::Builder::new().name("resources-etw".into()).spawn(move||{
                let mut log:EVENT_TRACE_LOGFILEW=std::mem::zeroed();
                log.LoggerName=name.as_mut_ptr();
                log.Anonymous1.ProcessTraceMode=PROCESS_TRACE_MODE_REAL_TIME|PROCESS_TRACE_MODE_EVENT_RECORD;
                log.Anonymous2.EventRecordCallback=Some(event);
                let trace=OpenTraceW(&mut log);
                if trace.Value==u64::MAX {return}
                if tx.send(()).is_ok(){ ProcessTrace(&trace,1,null(),null()); }
                CloseTrace(trace);
            }).ok()?);
            rx.recv_timeout(std::time::Duration::from_secs(3)).ok()?;
            Some(session)
        }
    }

    pub(super) fn sample(&mut self)->Option<(Option<Counts>,Counts)> {
        if self.consumer.as_ref()?.is_finished(){return None}
        let counts=std::mem::take(COUNTS.lock().ok()?.as_mut()?);
        let current=threads();
        let disk=self.owners.as_ref().zip(current.as_ref()).map(|(old,new)|{
            let mut out=Counts::new();
            for (tid,n) in counts.disk_threads {
                if let Some(&pid)=new.get(&tid).filter(|p|old.get(&tid)==Some(*p)) {
                    *out.entry(pid).or_default()+=n;
                }
            }
            out
        });
        self.owners=current;
        Some((disk,counts.network))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_layouts_and_truncation() {
        let mut data=[0u8;52];
        data[0]=7;data[4]=80;data[8]=50;data[40]=22;data[48]=33;
        for p in [TCP,UDP] {for op in [10,11,26,27] {
            assert_eq!(decode(p,op,true,&data),Some((false,7,80)));
        }}
        assert_eq!(decode(DISK,10,false,&data),Some((true,22,50)));
        assert_eq!(decode(DISK,11,true,&data),Some((true,33,50)));
        assert!(decode(DISK,10,true,&data[..48]).is_none());
        assert!(decode(TCP,13,true,&data).is_none());
    }
}
