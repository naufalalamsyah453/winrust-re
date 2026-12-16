//! What plays now, for the Dynamic Island: one thread that listens to Windows' media sessions (the same source as the player in
//! Quick settings, whose copy it keeps fresh too) and reads the track, its place and its cover when a player says that one of
//! them changed. It polls nothing, and it runs only between [`start`] and [`stop`].

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::ui::anim;
use crate::ui::island::{Cover, Place, Track};

/// A cover is kept at this many pixels a side: enough for the 52 px one at 400 %.
const COVER: u32 = 208;
/// A player that changes the track says so in several events: they are read once, this long after the first.
const SETTLE: Duration = Duration::from_millis(60);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ask {
    /// Another program plays now.
    Session,
    /// The title, the artist or the cover changed.
    Media,
    /// Paused, resumed, another place in the track.
    Place,
    Stop,
}

static ASK: Mutex<Option<Sender<Ask>>> = Mutex::new(None);
static NOW: Mutex<Option<Track>> = Mutex::new(None);
/// Counts the starts: a thread that was told to stop must not write over the next one's reading.
static RUN: AtomicU64 = AtomicU64::new(0);

/// Starts listening; `hwnd` gets `msg` each time [`now`] may have changed, the first time after the first reading.
pub fn start(hwnd: isize, msg: u32) {
    let (tx, rx) = channel();
    let run = RUN.fetch_add(1, Relaxed) + 1;
    *ASK.lock().unwrap() = Some(tx.clone());
    std::thread::spawn(move || listen(&tx, &rx, run, hwnd, msg));
}

/// Stops listening: the events are given back and the thread ends.
pub fn stop() {
    RUN.fetch_add(1, Relaxed);
    if let Some(tx) = ASK.lock().unwrap().take() {
        let _ = tx.send(Ask::Stop);
    }
    *NOW.lock().unwrap() = None;
}

/// Reads the player again (after a button of ours); nothing while nobody listens.
pub fn refresh() {
    if let Some(tx) = ASK.lock().unwrap().as_ref() {
        let _ = tx.send(Ask::Place);
    }
}

/// The last reading.
pub fn now() -> Option<Track> {
    NOW.lock().unwrap().clone()
}

/// The session that is listened to, with the tokens of its three events.
struct Heard {
    s: Session,
    tokens: [Option<i64>; 3],
}

impl Heard {
    fn new(s: Session, tx: &Sender<Ask>) -> Self {
        let on = |ask: Ask| {
            let tx = tx.clone();
            move || {
                let _ = tx.send(ask);
                Ok(())
            }
        };
        let (media, play, place) = (on(Ask::Media), on(Ask::Place), on(Ask::Place));
        let tokens = [
            s.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| media())).ok(),
            s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| play())).ok(),
            s.TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| place())).ok(),
        ];
        Self { s, tokens }
    }
}

impl Drop for Heard {
    fn drop(&mut self) {
        let [media, play, place] = self.tokens;
        let _ = media.map(|t| self.s.RemoveMediaPropertiesChanged(t));
        let _ = play.map(|t| self.s.RemovePlaybackInfoChanged(t));
        let _ = place.map(|t| self.s.RemoveTimelinePropertiesChanged(t));
    }
}

fn listen(tx: &Sender<Ask>, rx: &Receiver<Ask>, run: u64, hwnd: isize, msg: u32) {
    // SAFETY: COM for this thread.
    unsafe { _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    // (right after the sign-in the service may not be there yet)
    let manager = loop {
        if let Some(m) = Manager::RequestAsync().ok().and_then(|a| a.join().ok()) {
            break m;
        }
        if rx.recv_timeout(Duration::from_secs(5)) == Ok(Ask::Stop) {
            return;
        }
    };
    let other = tx.clone();
    let token = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
        let _ = other.send(Ask::Session);
        Ok(())
    }));
    let other = tx.clone();
    let sessions_token = manager.SessionsChanged(&TypedEventHandler::new(move |_, _| {
        let _ = other.send(Ask::Session);
        Ok(())
    }));
    let mut heard: Option<Heard> = None;
    let mut track: Option<Track> = None;
    let mut asks = vec![Ask::Session];
    while !asks.contains(&Ask::Stop) {
        let mut media = asks.iter().any(|a| *a != Ask::Place);
        let selected = select_session(&manager);
        if heard.as_ref().map(|h| &h.s) != selected.as_ref() {
            heard = selected.map(|s| Heard::new(s, tx));
            media = true;
        }
        track = heard.as_ref().and_then(|h| read(&h.s, track.filter(|_| !media)));
        {
            let mut now = NOW.lock().unwrap();
            if RUN.load(Relaxed) != run { break; }
            // Publish only from the current listener, never from one that was stopped.
            *crate::quick::MEDIA.lock().unwrap() = track.as_ref().map(|t| crate::quick::Media { title: t.title.clone(), artist: t.artist.clone(), playing: t.playing });
            now.clone_from(&track);
        }
        // SAFETY: a message to a window of ours; one that is gone gets nothing.
        unsafe { PostMessageW(hwnd as _, msg, 0, 0) };
        let first = match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(a) => a,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ask::Session,
            Err(_) => break,
        };
        if first != Ask::Stop {
            std::thread::sleep(SETTLE);
        }
        asks = std::iter::once(first).chain(rx.try_iter()).collect();
    }
    if let Ok(t) = token { let _ = manager.RemoveCurrentSessionChanged(t); }
    if let Ok(t) = sessions_token { let _ = manager.RemoveSessionsChanged(t); }
}

/// Prefer any playing session over a stale paused or stopped default session.
pub(crate) fn select_session(manager: &Manager) -> Option<Session> {
    let current = manager.GetCurrentSession().ok();
    let status = |s: &Session| s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).ok();
    if current.as_ref().is_some_and(|s| status(s) == Some(Status::Playing)) { return current; }
    let sessions = manager.GetSessions().ok();
    if let Some(all) = sessions.clone() {
        if let Some(s) = all.into_iter().find(|s| status(s) == Some(Status::Playing)) { return Some(s); }
    }
    let available = |s: &Session| !matches!(status(s), Some(Status::Closed | Status::Stopped));
    current.filter(available).or_else(|| sessions.and_then(|all| all.into_iter().find(available)))
}

pub(crate) fn source_name(s: &Session) -> String {
    s.SourceAppUserModelId().map(|v| v.to_string()).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "Media".into())
}

/// What the session says; `known`: the same track as before, whose names and cover need not be read again.
fn read(s: &Session, known: Option<Track>) -> Option<Track> {
    let status = s.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).ok();
    if matches!(status, Some(Status::Closed | Status::Stopped)) {
        return None;
    }
    let playing = status == Some(Status::Playing);
    let names = || {
        let p = s.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let text = |t: windows::core::Result<windows::core::HSTRING>| t.map(|t| t.to_string().trim().to_string()).unwrap_or_default();
        let cover = p.Thumbnail().ok().and_then(|t| cover(&t)).map(Arc::new);
        Some(Track { title: text(p.Title()), artist: text(p.Artist()), cover, ..Track::default() })
    };
    let mut t = known.or_else(names).unwrap_or_default();
    if t.title.is_empty() { t.title = source_name(s); }
    Some(Track { playing, place: place(s, playing), ..t })
}

/// Where the track is. Players report it now and then, with the time they did: the rest is counted from there.
fn place(s: &Session, playing: bool) -> Option<Place> {
    let t = s.GetTimelineProperties().ok()?;
    let (start, end, at) = (t.StartTime().ok()?.Duration, t.EndTime().ok()?.Duration, t.Position().ok()?.Duration);
    if end <= start {
        return None;
    }
    // FILETIME and the WinRT clock count the same: 100 ns since 1601
    let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos() as i64 / 100 + 116_444_736_000_000_000;
    Some(Place { at: placed_at(at - start, t.LastUpdatedTime().ok()?.UniversalTime, wall, playing), len: (end - start) / 10_000, stamp: anim::now_ms() })
}

/// The place in ms at `wall`, when it was `at` at `updated` (100 ns each). A player that never set the time of its report (or set
/// one ahead of now) is taken at its word.
fn placed_at(at: i64, updated: i64, wall: i64, playing: bool) -> i64 {
    const DAY: i64 = 24 * 3600 * 10_000_000;
    let ran = wall - updated;
    (at + if playing && (0..DAY).contains(&ran) { ran } else { 0 }) / 10_000
}

/// The middle square of the player's picture.
fn cover(t: &windows::Storage::Streams::IRandomAccessStreamReference) -> Option<Cover> {
    use windows::Storage::Streams::DataReader;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
        WICRect,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    let stream = t.OpenReadAsync().ok()?.join().ok()?;
    let size = u32::try_from(stream.Size().ok()?).ok().filter(|n| (1..=16 << 20).contains(n))?;
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    let got = reader.LoadAsync(size).ok()?.join().ok()?;
    let mut data = vec![0u8; got as usize];
    reader.ReadBytes(&mut data).ok()?;
    // SAFETY: WIC on this thread (COM is up); every buffer outlives the calls that read it.
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(&data).ok()?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        let cut = w.min(h);
        if cut == 0 || w.max(h) > 8192 {
            return None;
        }
        let clip = wic.CreateBitmapClipper().ok()?;
        clip.Initialize(&frame, &WICRect { X: ((w - cut) / 2) as i32, Y: ((h - cut) / 2) as i32, Width: cut as i32, Height: cut as i32 }).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&clip, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let side = cut.min(COVER);
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&conv, side, side, WICBitmapInterpolationModeFant).ok()?;
        let mut bytes = vec![0u8; (side * side * 4) as usize];
        scaler.CopyPixels(std::ptr::null(), side * 4, &mut bytes).ok()?;
        Some(Cover { side, px: bytes.as_chunks().0.iter().map(|p| u32::from_le_bytes(*p)).collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::placed_at;

    #[test]
    fn the_place_is_counted_from_the_players_last_report() {
        const S: i64 = 10_000_000;
        assert_eq!(placed_at(60 * S, 1000 * S, 1005 * S, true), 65_000);
        assert_eq!(placed_at(60 * S, 1000 * S, 1005 * S, false), 60_000, "paused: it stands where it was");
        assert_eq!(placed_at(60 * S, 0, 400 * 24 * 3600 * S, true), 60_000, "no time of the report");
        assert_eq!(placed_at(60 * S, 1005 * S, 1000 * S, true), 60_000, "a report from the future");
    }
}
