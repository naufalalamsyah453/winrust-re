//! The built-in video wallpaper: a Media Foundation source reader on a thread of its own decodes the user's video (on the graphics
//! card's decoder when there is one), and the desktop window draws what it hands over.
//!
//! * One thread, below normal priority. It reads the video as RGB32 (the reader converts on the GPU when it has a Direct3D manager,
//!   in software when it has not), keeps the clock of the video's own time stamps, and delivers at most [`Fps`](winrust_common::videowall::Fps)
//!   pictures a second: a picture is a copy of the frame (top-down BGRA) in [`Shared`] and one post to the window.
//! * Hardware first: the reader is opened with a D3D11 device manager and hardware transforms; if that does not open, or its first
//!   picture cannot be read, the thread opens it again without them (software decoding), so a PC without a usable decoder still plays.
//! * The window decides whether it is worth playing at all ([`env`], every second) and tells the thread to pause; a paused thread
//!   reads nothing and sleeps.
//! * At the end of the file the reader goes back to the start: the video is a loop.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Variant::VT_I8;
use windows::core::{GUID, Interface, PCWSTR};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
use winrust_common::videowall::Env;

/// One picture of the video: top-down BGRA, `w * h * 4` bytes.
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

/// What the thread and the window share.
struct Shared {
    stop: AtomicBool,
    pause: AtomicBool,
    /// A post is on its way: the thread makes no second one until the window has taken the frame.
    posted: AtomicBool,
    frame: Mutex<Option<Frame>>,
    hwnd: isize,
    msg: u32,
}

/// A running video wallpaper. Dropping it stops the thread.
pub struct Player {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    /// Starts decoding `path`, delivering at most `fps` pictures a second to the window `hwnd` as the message `msg`.
    /// `start_ms` and `end_ms` (0: the end) are the part of the video that loops.
    pub fn start(path: &std::path::Path, fps: u32, hwnd: HWND, msg: u32, start_ms: u64, end_ms: u64) -> Player {
        let shared = Arc::new(Shared { stop: AtomicBool::new(false), pause: AtomicBool::new(false), posted: AtomicBool::new(false), frame: Mutex::new(None), hwnd: hwnd as isize, msg });
        let (sh, p) = (shared.clone(), path.to_path_buf());
        let thread = std::thread::Builder::new().name("video-wallpaper".into()).spawn(move || run(&sh, &p, fps.clamp(1, 60), ms_to_100ns(start_ms), ms_to_100ns(end_ms))).ok();
        Player { shared, thread }
    }

    pub fn set_paused(&self, on: bool) {
        self.shared.pause.store(on, Ordering::Relaxed);
    }

    /// The newest picture, if one came since the last call.
    pub fn take(&self) -> Option<Frame> {
        let f = self.shared.frame.lock().ok()?.take();
        self.shared.posted.store(false, Ordering::Release);
        f
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// What the machine is doing now (see [`winrust_common::videowall::should_play`]). Plain queries, cheap enough for once a second.
pub fn env(own: HWND, other_live: bool) -> Env {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::StationsAndDesktops::{CloseDesktop, DESKTOP_SWITCHDESKTOP, OpenInputDesktop};
    use windows_sys::Win32::UI::Shell::SHQueryUserNotificationState;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, IsIconic, IsWindowVisible, IsZoomed};
    // SAFETY: plain queries with out-parameters that are locals.
    unsafe {
        // a game or a video in full screen (QUNS_BUSY = 2, QUNS_RUNNING_D3D_FULL_SCREEN = 3, QUNS_PRESENTATION_MODE = 4)
        let mut state = 0;
        let fullscreen = SHQueryUserNotificationState(&mut state) == 0 && matches!(state, 2..=4);
        // the window in front is maximized and is not the desktop's own or the shell's
        let fg = GetForegroundWindow();
        let covered = !fg.is_null() && fg != own && IsWindowVisible(fg) != 0 && IsIconic(fg) == 0 && IsZoomed(fg) != 0 && {
            let mut class = [0u16; 64];
            let n = GetClassNameW(fg, class.as_mut_ptr(), 64).max(0) as usize;
            !matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")
        };
        // the input desktop cannot be opened while the session is locked (the secure desktop is the input one)
        let input = OpenInputDesktop(0, 0, DESKTOP_SWITCHDESKTOP);
        let locked = input.is_null();
        if !locked {
            CloseDesktop(input);
        }
        let mut power: SYSTEM_POWER_STATUS = std::mem::zeroed();
        let battery_saver = GetSystemPowerStatus(&mut power) != 0 && power.SystemStatusFlag == 1;
        Env { fullscreen, covered, locked, battery_saver, other_live }
    }
}

/// Milliseconds as Media Foundation's 100 ns units.
fn ms_to_100ns(ms: u64) -> i64 {
    i64::try_from(ms.saturating_mul(10_000)).unwrap_or(i64::MAX)
}

// ---------------------------------------------------------------------------------------------------------------------
// the thread

fn run(sh: &Shared, path: &std::path::Path, fps: u32, start: i64, end: i64) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: plain calls for this thread; every MFStartup is balanced below.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if MFStartup(MF_VERSION, MFSTARTUP_FULL).is_err() {
            return;
        }
    }
    // hardware first; software when the reader does not open or never gives a picture
    for hardware in [true, false] {
        let mut src = match Source::open(path, hardware) {
            Ok(s) => s,
            Err(e) => {
                winrust_common::videowall::log(&format!("{} ({}): {e}", path.display(), if hardware { "hardware" } else { "software" }));
                continue;
            }
        };
        if play(sh, &mut src, fps, start, end) == Ended::Stopped {
            break;
        }
        winrust_common::videowall::log(&format!("{} ({}): no picture could be read", path.display(), if hardware { "hardware" } else { "software" }));
    }
    // SAFETY: balances the MFStartup above.
    unsafe {
        let _ = MFShutdown();
    }
}

#[derive(PartialEq, Eq)]
enum Ended {
    Stopped,
    /// Not one picture could be read: the next way of opening is tried.
    Failed,
}

/// An open reader with what its pictures look like. The device and its manager must outlive the reader.
struct Source {
    reader: IMFSourceReader,
    w: u32,
    h: u32,
    stride: i32,
    _device: Option<(ID3D11Device, IMFDXGIDeviceManager)>,
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

impl Source {
    /// Opens `path`; the error says which step failed (it goes to the log and to the trimmer's window).
    fn open(path: &std::path::Path, hardware: bool) -> Result<Source, String> {
        fn step<T>(what: &str, r: windows::core::Result<T>) -> Result<T, String> {
            r.map_err(|e| format!("{what}: {e}"))
        }
        let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
        // SAFETY: COM objects made here, every pointer is to a local that outlives its call.
        unsafe {
            let mut attrs = None;
            step("attributes", MFCreateAttributes(&mut attrs, 4))?;
            let attrs = attrs.ok_or("attributes: none")?;
            let mut device = None;
            if hardware {
                let (dev, manager) = d3d_manager().ok_or("no Direct3D 11 video device")?;
                step("device manager", attrs.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &manager))?;
                step("hardware transforms", attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1))?;
                step("video processing", attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1))?;
                device = Some((dev, manager));
            } else {
                step("video processing", attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1))?;
            }
            let reader = step("open the file", MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), &attrs))?;
            let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false); // no sound
            let ty = step("media type", MFCreateMediaType())?;
            step("media type", ty.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video))?;
            step("media type", ty.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32))?;
            step("convert to RGB (no decoder for this video?)", reader.SetCurrentMediaType(VIDEO, None, &ty))?;
            step("select the video", reader.SetStreamSelection(VIDEO, true))?;
            let mut s = Source { reader, w: 0, h: 0, stride: 0, _device: device };
            s.refresh().ok_or("the picture size is not known")?;
            Ok(s)
        }
    }

    /// The picture's size and stride, from the type the reader gives now.
    fn refresh(&mut self) -> Option<()> {
        // SAFETY: reads attributes of a type the reader owns.
        unsafe {
            let ty = self.reader.GetCurrentMediaType(VIDEO).ok()?;
            let size = ty.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let (w, h) = ((size >> 32) as u32, size as u32);
            if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 64_000_000 {
                return None;
            }
            self.stride = ty.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(0, |s| s as i32);
            (self.w, self.h) = (w, h);
        }
        Some(())
    }

    /// Goes to `at` (100 ns units).
    fn seek(&self, at: i64) {
        // SAFETY: a VT_I8 time; the variant lives through the call.
        unsafe {
            let mut pos = PROPVARIANT::default();
            let inner = &mut *pos.Anonymous.Anonymous;
            inner.vt = VT_I8;
            inner.Anonymous.hVal = at.max(0);
            let _ = self.reader.SetCurrentPosition(&GUID::zeroed(), &pos);
        }
    }

    /// The video's length in milliseconds, 0 when it is not known.
    fn duration_ms(&self) -> u64 {
        // SAFETY: reads a presentation attribute into a local variant.
        unsafe {
            self.reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
                .ok()
                .map_or(0, |v| u64::try_from(v.Anonymous.Anonymous.Anonymous.uhVal).unwrap_or(0) / 10_000)
        }
    }
}

/// A hardware D3D11 device (with the decoder's flag) lent to the reader through a DXGI device manager.
fn d3d_manager() -> Option<(ID3D11Device, IMFDXGIDeviceManager)> {
    // SAFETY: device creation with out-parameters that are locals.
    unsafe {
        let (mut dev, mut ctx) = (None, None);
        D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx)).ok()?;
        let (dev, ctx) = (dev?, ctx?);
        let _ = ctx.cast::<ID3D11Multithread>().ok()?.SetMultithreadProtected(true); // the reader's threads use it too
        let (mut token, mut manager) = (0, None);
        MFCreateDXGIDeviceManager(&mut token, &mut manager).ok()?;
        let manager = manager?;
        manager.ResetDevice(&dev, token).ok()?;
        Some((dev, manager))
    }
}

fn play(sh: &Shared, src: &mut Source, fps: u32, start: i64, end: i64) -> Ended {
    let interval = Duration::from_micros(1_000_000 / u64::from(fps));
    let (mut clock, mut clock_ts) = (Instant::now(), None::<i64>);
    let mut last_sent: Option<Instant> = None;
    let mut got_any = false;
    let mut misses = 0;
    if start > 0 {
        src.seek(start);
    }
    loop {
        if sh.stop.load(Ordering::Relaxed) {
            return Ended::Stopped;
        }
        if sh.pause.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(200));
            clock_ts = None; // the video's clock starts again from the next picture
            continue;
        }
        let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
        // SAFETY: out-parameters are locals.
        let read = unsafe { src.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample)) };
        if read.is_err() {
            return if got_any { Ended::Stopped } else { Ended::Failed };
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            if !got_any {
                return Ended::Failed;
            }
            src.seek(start);
            clock_ts = None;
            continue;
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 && src.refresh().is_none() {
            return if got_any { Ended::Stopped } else { Ended::Failed };
        }
        let Some(sample) = sample else {
            misses += 1;
            if !got_any && misses > 200 {
                return Ended::Failed;
            }
            continue;
        };
        // the loop's end (the trimmed part): back to its start
        if end > 0 && at >= end {
            src.seek(start);
            clock_ts = None;
            continue;
        }
        // keep the video's own pace: a picture is shown when its time stamp comes up on a clock started at the first one
        let base = *clock_ts.get_or_insert_with(|| {
            clock = Instant::now();
            at
        });
        let due = clock + Duration::from_nanos(((at - base).max(0) as u64).saturating_mul(100));
        let now = Instant::now();
        if due > now {
            sleep_unless_stopped(sh, due - now);
        } else if now - due > Duration::from_millis(250) {
            clock_ts = None; // far behind (a pause, a heavy moment): no catching up, start the clock again here
        }
        // only as many pictures as the choice allows reach the window
        if last_sent.is_some_and(|t| t.elapsed() < interval.mul_f32(0.9)) {
            got_any = true;
            continue;
        }
        let Some(frame) = copy(&sample, src) else {
            misses += 1;
            if !got_any && misses > 20 {
                return Ended::Failed;
            }
            continue;
        };
        got_any = true;
        last_sent = Some(Instant::now());
        if let Ok(mut slot) = sh.frame.lock() {
            *slot = Some(frame);
        }
        if !sh.posted.swap(true, Ordering::AcqRel) {
            // SAFETY: a posted message without pointers; a window that is gone just drops it.
            unsafe { PostMessageW(sh.hwnd as HWND, sh.msg, 0, 0) };
        }
    }
}

/// Sleeps `d` in short steps so that a stop is heard.
fn sleep_unless_stopped(sh: &Shared, d: Duration) {
    let end = Instant::now() + d;
    while !sh.stop.load(Ordering::Relaxed) {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

/// The sample's picture as top-down BGRA.
fn copy(sample: &IMFSample, src: &Source) -> Option<Frame> {
    let (w, h) = (src.w as usize, src.h as usize);
    let mut bgra = Vec::with_capacity(w * h * 4);
    // SAFETY: the buffer is locked for the copy and unlocked after; every row read is inside what the lock reports.
    unsafe {
        let buf = sample.ConvertToContiguousBuffer().ok()?;
        if let Ok(b2) = buf.cast::<IMF2DBuffer>() {
            // Lock2D hands over the top row and a pitch that is negative for a picture stored bottom-up
            let (mut first, mut pitch) = (std::ptr::null_mut(), 0i32);
            b2.Lock2D(&mut first, &mut pitch).ok()?;
            for y in 0..h {
                let row = first.offset(y as isize * pitch as isize);
                bgra.extend_from_slice(std::slice::from_raw_parts(row, w * 4));
            }
            let _ = b2.Unlock2D();
        } else {
            let (mut data, mut len) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut data, None, Some(&mut len)).ok()?;
            let pitch = if src.stride == 0 { w as isize * 4 } else { src.stride as isize };
            let fits = len as usize >= pitch.unsigned_abs() * h;
            if fits {
                // a negative stride is a bottom-up picture: its first row in memory is the last one
                let top = if pitch < 0 { data.offset((h as isize - 1) * -pitch) } else { data };
                for y in 0..h {
                    bgra.extend_from_slice(std::slice::from_raw_parts(top.offset(y as isize * pitch), w * 4));
                }
            }
            let _ = buf.Unlock();
            if !fits {
                return None;
            }
        }
    }
    Some(Frame { w: src.w, h: src.h, bgra })
}

// ---------------------------------------------------------------------------------------------------------------------
// the trimmer's window: a picture at a time, on the caller's thread (software decoding: a preview needs no GPU)

/// An open video for the trimmer window.
pub struct Preview {
    src: Source,
    pub duration_ms: u64,
}

impl Preview {
    /// Opens `path`; the error is a short English line naming the step that failed.
    pub fn open(path: &std::path::Path) -> Result<Preview, String> {
        // SAFETY: COM and Media Foundation for this thread; both are counted, so another user of them is not disturbed, and they stay up
        // for the life of the window (the process ends with it).
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED); // an apartment that is already set up is fine
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("Media Foundation: {e}"))?;
        }
        let src = Source::open(path, false)?;
        let duration_ms = src.duration_ms();
        Ok(Preview { src, duration_ms })
    }

    pub fn size(&self) -> (u32, u32) {
        (self.src.w, self.src.h)
    }

    /// The picture at `ms` (the first one at or after it), with the time it really has.
    pub fn at(&mut self, ms: u64) -> Option<(u64, Frame)> {
        self.src.seek(ms_to_100ns(ms));
        self.next()
    }

    /// The next picture and its time in milliseconds; None at the end of the video or when it cannot be read.
    pub fn next(&mut self) -> Option<(u64, Frame)> {
        for _ in 0..50 {
            let (mut flags, mut at, mut sample) = (0u32, 0i64, None);
            // SAFETY: out-parameters are locals.
            unsafe { self.src.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample)).ok()? };
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return None;
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                self.src.refresh()?;
            }
            if let Some(sample) = sample {
                let frame = copy(&sample, &self.src)?;
                return Some((u64::try_from(at).unwrap_or(0) / 10_000, frame));
            }
        }
        None
    }
}
