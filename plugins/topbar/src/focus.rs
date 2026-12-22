//! Which text field of another application has the keyboard focus, and where its caret is. The emoji picker opens only for one.
//! UI Automation is asked on a worker thread: a call into a hung application must never stop the bar.
use windows::{core::BOOL,Win32::{System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED},UI::Accessibility::*}};

const EDIT: i32 = 50004;
const COMBO: i32 = 50003;
const DOCUMENT: i32 = 50030;

/// A field that takes typed text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// The top-level window the keys must reach.
    pub window: isize,
    /// The screen point just under the caret (or under the field's left edge).
    pub caret: (i32, i32),
    /// Tells one field from another: the window and the field's rectangle.
    pub key: (isize, i32, i32, i32, i32),
}

/// Does a field of this kind take typed text? A password box never gets the picker, nor does a read-only one, nor a page.
pub fn accepts(control_type: i32, password: bool, read_only: bool, has_value: bool) -> bool {
    if password { return false }
    match control_type {
        EDIT => !read_only,
        COMBO | DOCUMENT => has_value && !read_only,
        _ => false,
    }
}

/// Typing a string into the focused window takes one keyboard event pair per UTF-16 unit.
pub fn units(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

/// The focused text field of another process, if there is one. Blocks on UI Automation: call it from a worker.
pub fn active_field() -> Option<Field> {
    use windows_sys::Win32::{Foundation::{POINT,RECT},Graphics::Gdi::ClientToScreen,System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{GetCursorPos,GetForegroundWindow,GetGUIThreadInfo,GetWindowThreadProcessId,GUITHREADINFO}};
    // SAFETY: COM on this thread only; every pointer is a local; the interfaces are released before CoUninitialize.
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_null() { return None }
        let mut pid = 0u32;
        let tid = GetWindowThreadProcessId(fg, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() || elevated(pid) { return None }
        let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let found = (|| -> Option<(i32, bool, bool, bool, RECT)> {
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
            let el = automation.GetFocusedElement().ok()?;
            if el.CurrentProcessId().ok()? as u32 != pid { return None }
            let kind = el.CurrentControlType().ok()?.0;
            let password = el.CurrentIsPassword().ok().is_some_and(|b: BOOL| b.as_bool());
            let value: Option<IUIAutomationValuePattern> = el.GetCurrentPatternAs(UIA_ValuePatternId).ok();
            let read_only = value.as_ref().is_some_and(|v| v.CurrentIsReadOnly().ok().is_some_and(|b| b.as_bool()));
            let r = el.CurrentBoundingRectangle().ok()?;
            Some((kind, password, read_only, value.is_some(), RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }))
        })();
        if init { CoUninitialize(); }
        let (kind, password, read_only, has_value, r) = found?;
        if !accepts(kind, password, read_only, has_value) || r.right <= r.left || r.bottom <= r.top { return None }
        // the caret of a classic control is exact; a modern one reports none, and the field's own corner stands in
        let mut gi: GUITHREADINFO = std::mem::zeroed();
        gi.cbSize = size_of::<GUITHREADINFO>() as u32;
        let mut caret = (r.left, r.bottom);
        if GetGUIThreadInfo(tid, &mut gi) != 0 && !gi.hwndCaret.is_null() && gi.rcCaret.bottom > gi.rcCaret.top {
            let mut p = POINT { x: gi.rcCaret.left, y: gi.rcCaret.bottom };
            if ClientToScreen(gi.hwndCaret, &mut p) != 0 { caret = (p.x, p.y + 4); }
        } else {
            let mut p: POINT = std::mem::zeroed();
            if GetCursorPos(&mut p) != 0 && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom { caret = (p.x, r.bottom.min(p.y + 24)); }
        }
        Some(Field { window: fg as isize, caret, key: (fg as isize, r.left, r.top, r.right, r.bottom) })
    }
}

/// A process that runs with more rights than ours cannot be typed into (UIPI drops the input), so the picker leaves it alone.
unsafe fn elevated(pid: u32) -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle,Security::{GetTokenInformation,TokenElevation,TOKEN_ELEVATION,TOKEN_QUERY},
        System::Threading::{OpenProcess,OpenProcessToken,PROCESS_QUERY_LIMITED_INFORMATION}};
    let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if p.is_null() { return true }
    let mut t = std::ptr::null_mut();
    let mut up = false;
    if OpenProcessToken(p, TOKEN_QUERY, &mut t) != 0 {
        let (mut e, mut n) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
        if GetTokenInformation(t, TokenElevation, &mut e as *mut _ as *mut _, size_of::<TOKEN_ELEVATION>() as u32, &mut n) != 0 && e.TokenIsElevated != 0 {
            up = !self_elevated();
        }
        CloseHandle(t);
    }
    CloseHandle(p);
    up
}

unsafe fn self_elevated() -> bool {
    use windows_sys::Win32::{Foundation::CloseHandle,Security::{GetTokenInformation,TokenElevation,TOKEN_ELEVATION,TOKEN_QUERY},System::Threading::{GetCurrentProcess,OpenProcessToken}};
    let mut t = std::ptr::null_mut();
    let mut me = false;
    if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t) != 0 {
        let (mut e, mut n) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0u32);
        me = GetTokenInformation(t, TokenElevation, &mut e as *mut _ as *mut _, size_of::<TOKEN_ELEVATION>() as u32, &mut n) != 0 && e.TokenIsElevated != 0;
        CloseHandle(t);
    }
    me
}

/// Types `s` into `window`: brings it forward, waits until it is, then sends each UTF-16 unit as a Unicode key event.
/// Returns whether the keys were sent. Blocks for a moment: call it from a worker.
pub fn type_into(window: isize, s: &str) -> bool {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::{SendInput,INPUT,INPUT_0,INPUT_KEYBOARD,KEYBDINPUT,KEYEVENTF_KEYUP,KEYEVENTF_UNICODE},
        WindowsAndMessaging::{GetForegroundWindow,IsWindow,SetForegroundWindow}};
    // SAFETY: input records are locals the call copies; the window handle is only asked about.
    unsafe {
        let w = window as _;
        if IsWindow(w) == 0 { return false }
        SetForegroundWindow(w);
        let mut ready = false;
        for _ in 0..30 {
            if GetForegroundWindow() == w { ready = true; break }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if !ready { return false }
        std::thread::sleep(std::time::Duration::from_millis(40));
        let key = |u: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: 0, wScan: u,
            dwFlags: KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 }, time: 0, dwExtraInfo: 0 } } };
        let events: Vec<INPUT> = units(s).into_iter().flat_map(|u| [key(u, false), key(u, true)]).collect();
        SendInput(events.len() as u32, events.as_ptr(), size_of::<INPUT>() as i32) as usize == events.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn text_boxes_take_the_picker_and_passwords_and_read_only_ones_do_not() {
        assert!(accepts(EDIT, false, false, true));
        assert!(!accepts(EDIT, true, false, true), "a password box");
        assert!(!accepts(EDIT, false, true, true), "read only");
        assert!(accepts(COMBO, false, false, true));
        assert!(!accepts(COMBO, false, false, false), "a list box without a value is not typed into");
        assert!(accepts(DOCUMENT, false, false, true), "an editing surface of a browser or a word processor");
        assert!(!accepts(DOCUMENT, false, true, true), "a page that is only read");
        assert!(!accepts(50000, false, false, true), "a button");
    }
    #[test] fn an_emoji_is_typed_as_surrogates_and_a_heart_keeps_its_variation_selector() {
        assert_eq!(units("😀"), vec![0xd83d, 0xde00]);
        assert_eq!(units("❤️"), vec![0x2764, 0xfe0f]);
        assert_eq!(units("a"), vec![97]);
    }
}
