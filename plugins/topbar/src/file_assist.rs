//! Companion for standard Open/Save dialogs. The normal-user helper reads only
//! the file name box, the file type box and whether the file view takes several
//! files. The bar moves the original dialog out of sight the moment it appears; the
//! chosen path or paths go into its file name box and its default button (Open,
//! Save or Select folder) is pressed, so the application receives the choice.
//! A cancelled picker puts the original dialog back where it was, untouched.
use std::{ffi::{OsStr,OsString}, os::windows::ffi::OsStrExt, path::PathBuf, sync::atomic::{AtomicBool, Ordering::Relaxed}};
use windows_sys::Win32::{Foundation::{HWND, RECT}, UI::WindowsAndMessaging::*};
use winrust_common::{reg, proc};
use winrust_ui::widgets::{browse,picker::{Mode,Choice,CompatFilter}};

/// The bar's timer that looks for a file dialog.
pub const TIMER:usize=91;
const PREF:&str="AssistFileDialogs";
const MAX_FIELD:usize=32_000;
static ENABLED:AtomicBool=AtomicBool::new(false);
static ACTIVE:AtomicBool=AtomicBool::new(false);
thread_local! { static LAST:std::cell::Cell<Option<Target>>=const { std::cell::Cell::new(None) }; }
fn key()->String{reg::user_path(r"HKCU\Software\WinRust\Topbar")}
/// On unless the user turned it off: a missing value means on.
fn pref_on()->bool{reg::get_dword(&key(),PREF)!=Some(0)}
pub fn init(){ENABLED.store(pref_on(),Relaxed);}
pub fn enabled()->bool{ENABLED.load(Relaxed)}
pub fn toggle()->bool{
    let on=!enabled();
    if !reg::set_dword(&key(),PREF,on as u32){return false}
    ENABLED.store(on,Relaxed);
    LAST.set(None);
    true
}

fn mode(title:&str)->Option<Mode>{
    match title.trim().to_lowercase().as_str(){
        "open"|"open file"|"open files"|"file upload"|"upload file"|"select file"|"choose file"|"choose file to upload"|"buka"|"pilih file"|"unggah file"|"buka berkas"|"pilih berkas"=>Some(Mode::Open),
        "save"|"save as"|"save image"|"save image as"|"save page as"|"save file"|"simpan"|"simpan sebagai"|"simpan gambar"|"simpan gambar sebagai"|"simpan halaman sebagai"=>Some(Mode::Save),
        "select folder"|"choose folder"|"pilih folder"=>Some(Mode::Folder),
        _=>None
    }
}

#[derive(Clone,Copy,PartialEq,Eq)]
struct Target { dialog:isize, field:isize, pid:u32, tid:u32, mode:Mode }
unsafe fn class(h:HWND)->String{
    let mut buf=[0u16;80];
    let n=GetClassNameW(h,buf.as_mut_ptr(),80);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
/// The window's ancestors below the dialog, nearest first.
unsafe fn ancestors(h:HWND,dialog:HWND)->Vec<(String,i32)>{
    let mut out=Vec::new();
    let mut p=unsafe{GetParent(h)};
    while !p.is_null() && p!=dialog && out.len()<8{
        out.push((unsafe{class(p)},unsafe{GetDlgCtrlID(p)}));
        p=unsafe{GetParent(p)};
    }
    out
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum FieldKind{Open,Save,Folder,Legacy}

/// Which file name box an edit control is, from its place in the dialog. The
/// address and search boxes match none of these.
fn field_kind(id:i32,parents:&[(String,i32)])->Option<FieldKind>{
    let class_at=|i:usize|parents.get(i).map_or("",|p|p.0.as_str());
    let id_at=|i:usize|parents.get(i).map_or(0,|p|p.1);
    if class_at(0)=="ComboBox"{
        // cmb13, the common Open dialog.
        if id_at(0)==1148 || class_at(1)=="ComboBoxEx32" && id_at(1)==1148{return Some(FieldKind::Open)}
        // The common Save dialog keeps its boxes inside the Explorer view.
        if matches!(class_at(1),"FloatNotifySink"|"FileNameControlHost"|"AppControlHost"){return Some(FieldKind::Save)}
    }
    // edt1 directly on the dialog: folder pickers and old dialogs.
    if parents.is_empty() && id==1152{return Some(FieldKind::Folder)}
    if parents.is_empty() && id==1001{return Some(FieldKind::Legacy)}
    None
}

#[derive(Default)]
struct Scan{
    field:isize,
    kind:Option<FieldKind>,
    ambiguous:bool,
    /// The dialog shows an Explorer folder view, so it browses files.
    view:bool,
    types:isize,
    dialog:isize,
}

unsafe extern "system" fn scan_child(h:HWND,data:isize)->i32{
    let scan=unsafe{&mut *(data as *mut Scan)};
    let name=unsafe{class(h)};
    if matches!(name.as_str(),"DUIViewWndClassName"|"SHELLDLL_DefView"){scan.view=true}
    let visible=unsafe{IsWindowVisible(h)}!=0;
    let style=unsafe{GetWindowLongW(h,GWL_STYLE)};
    let parents=unsafe{ancestors(h,scan.dialog as HWND)};
    let id=unsafe{GetDlgCtrlID(h)};
    // The file type list: a drop-down list (no edit box), cmb1 or in the Save view.
    if name=="ComboBox" && style & 3==CBS_DROPDOWNLIST &&
        (id==1136 && parents.is_empty() || parents.first().is_some_and(|p|matches!(p.0.as_str(),"FloatNotifySink"|"AppControlHost"))) && scan.types==0{
        scan.types=h as isize;
    }
    // Read-only, password and hidden boxes are never a file name.
    if name!="Edit" || !visible || style & (0x20|0x800)!=0{return 1}
    if let Some(kind)=field_kind(id,&parents){
        if scan.field!=0{scan.ambiguous=true}
        scan.field=h as isize;
        scan.kind=Some(kind);
    }
    1
}

unsafe fn scan(dialog:HWND)->Scan{
    let mut found=Scan{dialog:dialog as isize,..Scan::default()};
    unsafe{EnumChildWindows(dialog,Some(scan_child),&mut found as *mut Scan as isize)};
    found
}

/// The title decides when it is a known one. In other languages or with an
/// application's own title, only a dialog with a folder view counts.
fn resolve_mode(title:&str,kind:FieldKind,view:bool)->Option<Mode>{
    mode(title).or_else(||if !view{None}else{match kind{
        FieldKind::Open=>Some(Mode::Open),
        FieldKind::Save=>Some(Mode::Save),
        FieldKind::Folder=>Some(Mode::Folder),
        FieldKind::Legacy=>None,
    }})
}

unsafe fn window_text(h:HWND)->String{
    let mut buf=[0u16;1024];
    let mut n=0usize;
    if unsafe{SendMessageTimeoutW(h,WM_GETTEXT,buf.len(),buf.as_mut_ptr() as isize,SMTO_ABORTIFHUNG|SMTO_BLOCK,500,&mut n)}==0{return String::new()}
    String::from_utf16_lossy(&buf[..n.min(buf.len()-1)])
}

unsafe fn identify_window(dialog:HWND)->Option<(isize,isize,Mode)>{unsafe{identify_in(dialog,true)}}

/// `shown`: the dialog must be visible (the bar looks at what the user sees; the helper at a dialog the bar already put away).
unsafe fn identify_in(dialog:HWND,shown:bool)->Option<(isize,isize,Mode)>{
    if dialog.is_null() || unsafe{class(dialog)}!="#32770" || (shown && unsafe{IsWindowVisible(dialog)}==0) {return None}
    let mut caption=[0u16;128];
    let n=unsafe{GetWindowTextW(dialog,caption.as_mut_ptr(),128)};
    let found=unsafe{scan(dialog)};
    if found.field==0 || found.ambiguous{return None}
    let mode=resolve_mode(&String::from_utf16_lossy(&caption[..n.max(0) as usize]),found.kind?,found.view)?;
    Some((found.field,found.types,mode))
}

unsafe fn identify(dialog:HWND)->Option<Target>{unsafe{identify_target(dialog,true)}}

unsafe fn identify_target(dialog:HWND,shown:bool)->Option<Target>{
    let (field,_,mode)=unsafe{identify_in(dialog,shown)}?;
    let mut pid=0;
    let tid=unsafe{GetWindowThreadProcessId(dialog,&mut pid)};
    if pid==0 || tid==0 || pid==std::process::id(){return None}
    let mut owner=0;
    if unsafe{GetWindowThreadProcessId(field as HWND,&mut owner)}!=tid || owner!=pid {return None}
    Some(Target{dialog:dialog as isize,field,pid,tid,mode})
}

/// The extensions of a file type entry such as "Images (*.png;*.jpg)". None:
/// every file, or a label that names no pattern.
pub(crate) fn parse_filter(label:&str)->Option<CompatFilter>{
    let mut extensions=Vec::new();
    for token in label.split(|c:char|matches!(c,';'|','|'('|')'|' ')){
        let Some(ext)=token.strip_prefix("*.") else{continue};
        if ext=="*"{return None}
        if !ext.is_empty() && ext.len()<=16 && ext.chars().all(|c|c.is_ascii_alphanumeric()||matches!(c,'_'|'-')){
            extensions.push(ext.to_ascii_lowercase());
        }
        if extensions.len()==64{break}
    }
    (!extensions.is_empty()).then(||CompatFilter{label:label.chars().filter(|c|!c.is_control()).take(80).collect(),extensions})
}

/// Only the file name, never a folder the application put in the box.
fn suggested_name(text:&str)->Option<PathBuf>{
    let name=text.trim().trim_matches('"').rsplit(['\\','/']).next()?;
    (!name.is_empty() && name.chars().count()<=255 && !name.chars().any(|c|c.is_control()||matches!(c,':'|'*'|'?'|'"'|'<'|'>'|'|')))
        .then(||PathBuf::from(name))
}

/// Asks `probe` until it answers (`None`: not yet), at most `tries` times with `pause` between. No answer means one file.
fn poll_until(mut probe:impl FnMut()->Option<bool>,tries:u32,pause:std::time::Duration)->bool{
    for n in 0..tries{
        if let Some(answer)=probe(){return answer}
        if n+1<tries{std::thread::sleep(pause)}
    }
    false
}

/// Whether the dialog's file view takes several files. The bar hands the dialog over when it is shown, before Windows has built the
/// file view, so the view is waited for (at most two seconds). Anything that cannot be read means one file.
fn allows_multiple(dialog:HWND)->bool{
    use windows::Win32::{Foundation::HWND as ComHwnd,System::{Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED},Variant::VARIANT},UI::Accessibility::*};
    use windows::core::BSTR;
    unsafe{
        if CoInitializeEx(None,COINIT_MULTITHREADED).is_err(){return false}
        let answer=poll_until(||(||->windows::core::Result<bool>{
            let automation:IUIAutomation=CoCreateInstance(&CUIAutomation,None,CLSCTX_INPROC_SERVER)?;
            let root=automation.ElementFromHandle(ComHwnd(dialog as _))?;
            let items=automation.CreatePropertyCondition(UIA_ClassNamePropertyId,&VARIANT::from(BSTR::from("UIItemsView")))?;
            let view=root.FindFirst(TreeScope_Descendants,&items)?;
            let selection:IUIAutomationSelectionPattern=view.GetCurrentPatternAs(UIA_SelectionPatternId)?;
            Ok(selection.CurrentCanSelectMultiple()?.as_bool())
        })().ok(),40,std::time::Duration::from_millis(50));
        CoUninitialize();
        answer
    }
}

fn accepts_count(multiple: bool, count: usize) -> bool {
    count == 1 || (multiple && count > 1)
}

/// What goes into the file name box: one path as it is, several quoted, the way
/// the Windows dialog writes its own multiple selection.
fn field_text(paths:&[PathBuf])->Option<OsString>{
    if paths.is_empty() || paths.iter().any(|p|!p.is_absolute()){return None}
    if let [only]=paths{return Some(only.clone().into_os_string())}
    let mut out=OsString::new();
    for (n,path) in paths.iter().enumerate(){
        if path.as_os_str().to_string_lossy().contains('"'){return None}
        out.push(if n==0{"\""}else{" \""});
        out.push(path);
        out.push("\"");
    }
    (out.encode_wide().count()<MAX_FIELD).then_some(out)
}

/// Writes the box and, for a list, reads it back: a cut-off list must not pass
/// for the whole selection.
unsafe fn fill(field:HWND,text:&OsStr,several:bool)->bool{
    let wide=winrust_common::wide_os(text);
    let mut result=0usize;
    if unsafe{SendMessageTimeoutW(field,WM_SETTEXT,0,wide.as_ptr() as isize,SMTO_ABORTIFHUNG|SMTO_BLOCK,750,&mut result)}==0 || result==0{return false}
    if !several{return true}
    let mut back=vec![0u16;wide.len()+1];
    let mut n=0usize;
    if unsafe{SendMessageTimeoutW(field,WM_GETTEXT,back.len(),back.as_mut_ptr() as isize,SMTO_ABORTIFHUNG|SMTO_BLOCK,750,&mut n)}==0{return false}
    back.get(..n)==wide.get(..wide.len()-1)
}

pub fn tick(){
    if !enabled() || ACTIVE.load(Relaxed){return}
    let fg=unsafe{GetForegroundWindow()};
    if let Some(last)=LAST.get(){
        if unsafe{IsWindow(last.dialog as HWND)}!=0 {if last.dialog==fg as isize && unsafe{identify(fg)}==Some(last){return}}
        else{LAST.set(None)}
    }
    let Some(t)=(unsafe{identify(fg)}) else{return};
    begin(t);
}

/// A window of another program was just shown (the bar's window-event hook tells it, in microseconds, instead of the next tick): a
/// dialog that may be a file dialog is made see-through first, so not one frame of it is drawn while it is looked at, then either
/// taken over (put out of sight) or, when it is some other dialog, made opaque again at once.
pub fn shown(w:HWND){
    if !enabled() || ACTIVE.load(Relaxed) || w.is_null(){return}
    unsafe{
        if class(w)!="#32770" || GetAncestor(w,GA_PARENT)!=GetDesktopWindow(){return}
        let mut pid=0;
        if GetWindowThreadProcessId(w,&mut pid)==0 || pid==std::process::id(){return}
        let veiled=veil(w);
        match identify(w){
            Some(t)=>{ if LAST.get()!=Some(t){begin(t)} }
            None=>{}
        }
        if veiled{unveil(w)}
    }
}

/// Makes `w` fully transparent (a layered window at alpha 0); false when it is layered already (then it is left alone).
unsafe fn veil(w:HWND)->bool{
    unsafe{
        let ex=GetWindowLongPtrW(w,GWL_EXSTYLE);
        if ex&(WS_EX_LAYERED as isize)!=0{return false}
        SetWindowLongPtrW(w,GWL_EXSTYLE,ex|WS_EX_LAYERED as isize);
        if SetLayeredWindowAttributes(w,0,0,LWA_ALPHA)==0{
            SetWindowLongPtrW(w,GWL_EXSTYLE,ex);
            return false
        }
        true
    }
}

/// Undoes [`veil`]: opaque again, and not layered.
unsafe fn unveil(w:HWND){
    unsafe{
        if IsWindow(w)==0{return}
        SetLayeredWindowAttributes(w,0,255,LWA_ALPHA);
        let ex=GetWindowLongPtrW(w,GWL_EXSTYLE);
        SetWindowLongPtrW(w,GWL_EXSTYLE,ex&!(WS_EX_LAYERED as isize));
        windows_sys::Win32::Graphics::Gdi::RedrawWindow(w,std::ptr::null(),std::ptr::null_mut(),windows_sys::Win32::Graphics::Gdi::RDW_INVALIDATE|windows_sys::Win32::Graphics::Gdi::RDW_FRAME|windows_sys::Win32::Graphics::Gdi::RDW_ALLCHILDREN);
    }
}

/// Takes a recognized dialog over: parks it and starts the helper that shows the WinRust picker.
fn begin(t:Target){
    LAST.set(Some(t));
    ACTIVE.store(true,Relaxed);
    let home=unsafe{park(t.dialog as HWND)}; // out of sight before it is drawn on the screen
    if std::thread::Builder::new().name("dialog-assist".into()).spawn(move||{
        struct Reset;
        impl Drop for Reset{fn drop(&mut self){ACTIVE.store(false,Relaxed);}}
        let _reset=Reset;
        let dialog=t.dialog as HWND;
        // whatever happens to the helper, the application's dialog never stays hidden
        struct Back(HWND,Option<[i32;4]>);
        impl Drop for Back{fn drop(&mut self){unsafe{bring_back(self.0,self.1)}}}
        let _back=Back(dialog,home);
        let Ok(exe)=std::env::current_exe() else{return};
        if let Ok(child)=proc::spawn_as_user(&exe,&["--assist-file".into(),t.dialog.to_string(),t.pid.to_string(),home.map_or(String::new(),|r|format!("{},{},{},{}",r[0],r[1],r[2],r[3]))]){
            unsafe{AllowSetForegroundWindow(child.pid());}
            let _=child.wait_for(u32::MAX);
        }
    }).is_err(){ACTIVE.store(false,Relaxed);}
}

pub fn assist(){
    if proc::elevated() || !pref_on(){return}
    // the bar has already put the dialog away: it is named by the arguments, not found by being in front
    let Some(dialog)=std::env::args().nth(2).and_then(|a|a.parse::<isize>().ok()).map(|h|h as HWND) else{return};
    let Some(t)=(unsafe{identify_target(dialog,false)}) else{return};
    if std::env::args().nth(3)!=Some(t.pid.to_string()){return}
    let Some(app)=proc::exe_name(t.pid) else{return};
    let types=unsafe{identify_in(dialog,false)}.map_or(0,|w|w.1);
    let filter=(types!=0).then(||unsafe{window_text(types as HWND)}).and_then(|label|parse_filter(&label));
    let suggested=(t.mode==Mode::Save).then(||unsafe{window_text(t.field as HWND)}).and_then(|text|suggested_name(&text));
    // where the dialog was before the bar moved it out of sight
    let home:Option<[i32;4]>=std::env::args().nth(4).and_then(|a|{let v:Vec<i32>=a.split(',').filter_map(|n|n.parse().ok()).collect();(v.len()==4).then(||[v[0],v[1],v[2],v[3]])});
    let over=home;
    let multiple=t.mode==Mode::Open && allows_multiple(dialog);
    // the window the dialog belongs to: the one that was active before the dialog, and the one to be active again after it
    let owner=unsafe{GetWindow(dialog,GW_OWNER)};
    let choice=browse::assist(browse::Assist{mode:t.mode,app,suggested,filter,over,multiple,start:None});
    let paths=match choice{
        Choice::Open(paths) if t.mode==Mode::Open && accepts_count(multiple,paths.len())=>paths,
        Choice::Folder(path) if t.mode==Mode::Folder=>vec![path],
        Choice::Save(path) if t.mode==Mode::Save=>vec![path],
        Choice::Cancel=>{
            // closing the WinRust picker closes the whole dialog: the original one does not appear
            unsafe{dismiss(dialog,home,owner)};
            return
        }
        _=>{unsafe{bring_back(dialog,home)};return} // the original dialog was asked for (or the choice does not fit it)
    };
    let Some(text)=field_text(&paths) else{
        unsafe{bring_back(dialog,home);notify(dialog,"The selection is too long for this dialog. Choose fewer files.")};
        return
    };
    if !pref_on(){return}
    unsafe{
        // the dialog stays out of sight while the choice goes in and it closes: bringing it back first is what made it blink
        if needs_original(t.mode,&paths){bring_back(dialog,home)}
        if identify_target(dialog,true)!=Some(t){bring_back(dialog,home);return}
        if !fill(t.field as HWND,&text,paths.len()>1){
            bring_back(dialog,home);
            notify(dialog,"This application did not accept the selection. Use its original dialog.");
        }else{
            // the choice is made: confirm the dialog (Open, Save or Select folder) so the application receives it
            PostMessageW(dialog,WM_COMMAND,IDOK as usize,0);
            if wait_closed(dialog,600){settle(dialog,owner)}
            else{bring_back(dialog,home)} // it asks something (or refused): the person must see it
        }
    }
}

/// Saving over a file makes the application ask in the original dialog, so that one must be on screen.
fn needs_original(mode:Mode,paths:&[PathBuf])->bool{
    mode==Mode::Save && paths.iter().any(|p|p.exists())
}

/// Whether the dialog is gone within `ms` milliseconds.
unsafe fn wait_closed(dialog:HWND,ms:u64)->bool{
    for _ in 0..ms.div_ceil(25){
        if unsafe{IsWindow(dialog)}==0{return true}
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    (unsafe{IsWindow(dialog)})==0
}

/// Makes `window` the foreground window. A process that has no window in front may not; a harmless key event (F24) first gives it the right.
unsafe fn force_foreground(window:HWND){
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event,KEYEVENTF_KEYUP};
    unsafe{
        keybd_event(0x87,0,0,0);
        keybd_event(0x87,0,KEYEVENTF_KEYUP,0);
        SetForegroundWindow(window);
    }
}

/// Waits for the dialog to close (it was told to), then returns the focus to the window it belonged to.
unsafe fn settle(dialog:HWND,owner:HWND){
    for _ in 0..60{
        if unsafe{IsWindow(dialog)}==0{break}
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    if unsafe{IsWindow(dialog)}==0 && !owner.is_null() && unsafe{IsWindow(owner)}!=0 && unsafe{IsWindowVisible(owner)}!=0{
        unsafe{force_foreground(owner)};
    }
}

/// The WinRust picker was closed without a choice: the dialog is cancelled without ever being seen again, and the focus goes back.
unsafe fn dismiss(dialog:HWND,home:Option<[i32;4]>,owner:HWND){
    if unsafe{IsWindow(dialog)}==0{return}
    unsafe{
        // back in its place (an application may remember it), but not shown
        let (x,y)=home.map_or((-32000,-32000),|r|(r[0],r[1]));
        SetWindowPos(dialog,std::ptr::null_mut(),x,y,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE|SWP_HIDEWINDOW);
        PostMessageW(dialog,WM_COMMAND,IDCANCEL as usize,0);
        settle(dialog,owner);
        // an application that did not close it: it is shown again rather than lost
        bring_back(dialog,home);
    }
}

/// Puts the dialog back where it was and makes it the foreground window, so the focus returns to its application when it closes.
unsafe fn bring_back(dialog:HWND,home:Option<[i32;4]>){
    if unsafe{IsWindow(dialog)}==0{return}
    unsafe{
        if let Some(r)=home{SetWindowPos(dialog,std::ptr::null_mut(),r[0],r[1],0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_SHOWWINDOW);}
        force_foreground(dialog);
    }
}

/// Moves the other application's dialog out of sight (it stays visible to the system, so it keeps working and keeps its place in the
/// activation order) and returns where it was.
unsafe fn park(dialog:HWND)->Option<[i32;4]>{
    let mut r:RECT=unsafe{std::mem::zeroed()};
    if unsafe{GetWindowRect(dialog,&mut r)}==0{return None}
    unsafe{SetWindowPos(dialog,std::ptr::null_mut(),-32000,-32000,0,0,SWP_NOSIZE|SWP_NOZORDER|SWP_NOACTIVATE)};
    Some([r.left,r.top,r.right,r.bottom])
}

unsafe fn notify(dialog:HWND,message:&str){
    unsafe{MessageBoxW(dialog,winrust_common::wide(message).as_ptr(),winrust_common::wide("WinRust Explorer").as_ptr(),MB_OK|MB_ICONINFORMATION)};
}

#[cfg(test)]
mod tests{
    #[test]fn a_veiled_window_is_transparent_and_comes_back_plain(){
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        let w=unsafe{CreateWindowExW(0,winrust_common::wide("STATIC").as_ptr(),winrust_common::wide("veil").as_ptr(),WS_POPUP,0,0,10,10,std::ptr::null_mut(),std::ptr::null_mut(),GetModuleHandleW(std::ptr::null()),std::ptr::null())};
        assert!(!w.is_null());
        let ex=||unsafe{GetWindowLongPtrW(w,GWL_EXSTYLE)} as u32;
        assert_eq!(ex()&WS_EX_LAYERED,0);
        unsafe{
            assert!(veil(w));
            assert_ne!(ex()&WS_EX_LAYERED,0);
            assert!(!veil(w),"already layered: left alone");
            unveil(w);
        }
        assert_eq!(ex()&WS_EX_LAYERED,0);
        unsafe{DestroyWindow(w)};
    }
    use super::*;
    #[test]fn only_recognized_file_titles(){
        assert_eq!(mode("File Upload"),Some(Mode::Open));
        assert_eq!(mode("Simpan Gambar Sebagai"),Some(Mode::Save));
        assert_eq!(mode("Select Folder"),Some(Mode::Folder));
        for s in ["Open with","Save password","Run","", "File Upload - preferences"]{assert_eq!(mode(s),None)}
    }

    fn parents(list:&[(&str,i32)])->Vec<(String,i32)>{list.iter().map(|(c,i)|((*c).to_owned(),*i)).collect()}
    #[test]fn file_name_boxes_by_position(){
        assert_eq!(field_kind(1148,&parents(&[("ComboBox",1148),("ComboBoxEx32",1148)])),Some(FieldKind::Open));
        assert_eq!(field_kind(1001,&parents(&[("ComboBox",0),("FloatNotifySink",0),("DirectUIHWND",0)])),Some(FieldKind::Save));
        assert_eq!(field_kind(1152,&[]),Some(FieldKind::Folder));
        // The address bar.
        assert_eq!(field_kind(41477,&parents(&[("ComboBox",0),("ComboBoxEx32",41477),("Address Band Root",0)])),None);
    }
    #[test]fn unknown_titles_need_a_folder_view(){
        assert_eq!(resolve_mode("Anhängen",FieldKind::Open,true),Some(Mode::Open));
        assert_eq!(resolve_mode("名前を付けて保存",FieldKind::Save,true),Some(Mode::Save));
        assert_eq!(resolve_mode("Run",FieldKind::Open,false),None);
        assert_eq!(resolve_mode("Save As",FieldKind::Open,false),Some(Mode::Save));
    }
    #[test]fn the_file_view_is_waited_for_before_deciding_on_several_files(){
        let pause=std::time::Duration::from_millis(1);
        let mut calls=0;
        // the view appears on the third try: its answer counts
        assert!(poll_until(||{calls+=1;(calls>=3).then_some(true)},10,pause));
        assert_eq!(calls,3);
        // a single-selection view answers at once and is not waited for again
        let mut calls=0;
        assert!(!poll_until(||{calls+=1;Some(false)},10,pause));
        assert_eq!(calls,1);
        // no view ever: one file, after the tries are used up
        let mut calls=0;
        assert!(!poll_until(||{calls+=1;None},4,pause));
        assert_eq!(calls,4);
    }
    #[test]fn only_saving_over_a_file_needs_the_original_dialog(){
        let existing=std::env::current_exe().unwrap();
        let missing=PathBuf::from(r"C:\wr-missing-file.bin");
        assert!(needs_original(Mode::Save,std::slice::from_ref(&existing)));
        assert!(!needs_original(Mode::Save,std::slice::from_ref(&missing)));
        assert!(!needs_original(Mode::Open,&[existing.clone()]));
        assert!(!needs_original(Mode::Folder,&[existing]));
    }
    #[test]fn single_file_dialog_rejects_lists_before_filling(){
        for multi in [false,true] {
            assert!(!accepts_count(multi,0));
            assert!(accepts_count(multi,1));
            assert_eq!(accepts_count(multi,2),multi);
        }
    }
    #[test]fn several_paths_are_quoted_and_bounded(){
        let a=PathBuf::from(r"C:\d\a b.txt");
        let b=PathBuf::from(r"C:\d\é.txt");
        assert_eq!(field_text(std::slice::from_ref(&a)),Some(a.clone().into_os_string()));
        assert_eq!(field_text(&[a.clone(),b]),Some(OsString::from(r#""C:\d\a b.txt" "C:\d\é.txt""#)));
        assert_eq!(field_text(&[]),None);
        assert_eq!(field_text(&[a.clone(),PathBuf::from("relative.txt")]),None);
        let long=PathBuf::from(format!(r"C:\{}","x".repeat(MAX_FIELD)));
        assert_eq!(field_text(&[a,long]),None);
    }
    #[test]fn type_and_name_boxes_are_parsed_strictly(){
        assert_eq!(parse_filter("Images (*.PNG;*.jpg)").unwrap().extensions,["png","jpg"]);
        assert_eq!(parse_filter("All files (*.*)"),None);
        assert_eq!(parse_filter("Text Documents"),None);
        assert_eq!(suggested_name(r"C:\Users\a\photo.png"),Some(PathBuf::from("photo.png")));
        assert_eq!(suggested_name("résumé.pdf"),Some(PathBuf::from("résumé.pdf")));
        for s in ["",r"C:\folder\","*.txt","a:b"]{assert_eq!(suggested_name(s),None,"{s}")}
    }
}


/// Checks detection against the dialogs Windows really creates. Runs on CI,
/// which has a desktop session; skipped elsewhere so no window pops up.
#[cfg(test)]
mod windows_dialogs{
    use super::*;
    use std::time::{Duration,Instant};
    use windows::core::{PCWSTR,w};
    use windows::Win32::{
        System::Com::{CoCreateInstance,CoInitializeEx,CoTaskMemFree,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED,COINIT_MULTITHREADED},
        UI::Shell::{Common::COMDLG_FILTERSPEC,FileOpenDialog,FileSaveDialog,IFileDialog,IFileOpenDialog,FOS_ALLOWMULTISELECT,SIGDN_FILESYSPATH},
    };

    // These tests used to race for the first visible #32770 in the test
    // process. Give each case its own process and serialize desktop access.
    // The outer deadline also covers COM calls that never return to Rust.
    static DESKTOP: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const CASE: &str = "WINRUST_DIALOG_TEST_CASE";

    fn isolated(test: &str, run: fn(bool)) {
        if std::env::var_os("GITHUB_ACTIONS").is_none() { return }
        if let Ok(value) = std::env::var(CASE) {
            run(value.parse::<bool>().unwrap());
            println!("WINRUST_DIALOG_COMPLETED");
            return
        }
        let _guard = DESKTOP.lock().unwrap_or_else(|e| e.into_inner());
        for value in [false, true] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", test, "--nocapture"])
                .env(CASE, value.to_string())
                .stdout(std::process::Stdio::piped())
                .spawn().expect("start isolated Windows dialog test");
            let start = Instant::now();
            loop {
                if child.try_wait().unwrap().is_some() { break }
                if start.elapsed() >= Duration::from_secs(60) {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!("{test} ({value}): Windows dialog timed out after 60 seconds");
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let output = child.wait_with_output().unwrap();
            let log = String::from_utf8_lossy(&output.stdout);
            // libtest also exits successfully if an exact filter matches zero tests.
            assert!(output.status.success() && log.contains("WINRUST_DIALOG_COMPLETED"),
                "{test} ({value}) failed or did not run: {log}");
        }
    }

    fn finish_dialog<T>(shown: std::thread::JoinHandle<T>, dialog: isize) -> T {
        let start = Instant::now();
        while !shown.is_finished() {
            if start.elapsed() >= Duration::from_secs(10) {
                unsafe { PostMessageW(dialog as HWND, WM_CLOSE, 0, 0); }
                panic!("Windows did not finish the dialog command within 10 seconds");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        shown.join().unwrap()
    }

    unsafe extern "system" fn find_dialog(h:HWND,data:isize)->i32{
        let mut pid=0;
        unsafe{GetWindowThreadProcessId(h,&mut pid)};
        if pid==std::process::id() && unsafe{class(h)}=="#32770" && unsafe{IsWindowVisible(h)}!=0{
            unsafe{*(data as *mut isize)=h as isize};
            return 0
        }
        1
    }
    unsafe extern "system" fn describe(h:HWND,data:isize)->i32{
        let out=unsafe{&mut *(data as *mut (isize,String))};
        let parents=unsafe{ancestors(h,out.0 as HWND)};
        out.1.push_str(&format!("{} id={} visible={} style={:#x} <- {parents:?}\n",unsafe{class(h)},unsafe{GetDlgCtrlID(h)},unsafe{IsWindowVisible(h)},unsafe{GetWindowLongW(h,GWL_STYLE)}));
        1
    }
    fn check(save:bool){
        // The title is one WinRust does not know, so only the structure decides.
        let shown=std::thread::spawn(move||unsafe{
            CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap();
            {
                let clsid=if save{&FileSaveDialog}else{&FileOpenDialog};
                let dialog:IFileDialog=CoCreateInstance(clsid,None,CLSCTX_INPROC_SERVER).unwrap();
                let types=[COMDLG_FILTERSPEC{pszName:w!("Pictures (*.png;*.jpg)"),pszSpec:PCWSTR(w!("*.png;*.jpg").0)}];
                dialog.SetFileTypes(&types).unwrap();
                dialog.SetTitle(w!("Lampirkan sesuatu")).unwrap();
                if save{dialog.SetFileName(w!("contoh.png")).unwrap();}
                let _=dialog.Show(None);
            }
            CoUninitialize();
        });
        let start=Instant::now();
        let mut dialog=0isize;
        let mut result=None;
        while start.elapsed()<Duration::from_secs(30) && result.is_none(){
            std::thread::sleep(Duration::from_millis(100));
            dialog=0;
            unsafe{EnumWindows(Some(find_dialog),&mut dialog as *mut isize as isize)};
            if dialog!=0{
                // Give the view a moment to finish building its file type list.
                let found=unsafe{identify_window(dialog as HWND)};
                if found.is_some_and(|f|f.1!=0) || start.elapsed()>Duration::from_secs(10){result=found;}
            }
        }
        assert!(dialog!=0,"the dialog never appeared");
        let mut tree=(dialog,String::new());
        unsafe{EnumChildWindows(dialog as HWND,Some(describe),&mut tree as *mut (isize,String) as isize)};
        let texts=result.map(|(field,types,_)|unsafe{(window_text(field as HWND),if types==0{String::new()}else{window_text(types as HWND)})});
        unsafe{PostMessageW(dialog as HWND,WM_COMMAND,IDCANCEL as usize,0)};
        finish_dialog(shown,dialog);
        let Some((_,_,found))=result else{panic!("not recognized:\n{}",tree.1)};
        assert_eq!(found,if save{Mode::Save}else{Mode::Open},"{}",tree.1);
        let (name,filter)=texts.unwrap();
        // Windows leaves the extension out when the user hides known extensions.
        if save{
            let name=suggested_name(&name);
            assert!(name==Some(PathBuf::from("contoh.png"))||name==Some(PathBuf::from("contoh")),"name {name:?}\n{}",tree.1);
        }
        assert_eq!(parse_filter(&filter).map(|f|f.extensions),Some(vec!["png".into(),"jpg".into()]),"filter {filter:?}\n{}",tree.1);
    }
    /// Fills a real Open dialog with two files and presses Open, then asks
    /// Windows what was picked.
    fn pick_two(multiple:bool){
        let dir=std::env::temp_dir().join(format!("wr-assist-{}-{multiple}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files=vec![dir.join("one file.txt"),dir.join("two.txt")];
        for f in &files{std::fs::write(f,b"x").unwrap();}
        let shown=std::thread::spawn(move||unsafe{
            CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap();
            let picked={
                let dialog:IFileOpenDialog=CoCreateInstance(&FileOpenDialog,None,CLSCTX_INPROC_SERVER).unwrap();
                if multiple{
                    let options=dialog.GetOptions().unwrap();
                    dialog.SetOptions(options|FOS_ALLOWMULTISELECT).unwrap();
                }
                dialog.Show(None).ok().map(|()|{
                    let items=dialog.GetResults().unwrap();
                    (0..items.GetCount().unwrap()).map(|i|{
                        let name=items.GetItemAt(i).unwrap().GetDisplayName(SIGDN_FILESYSPATH).unwrap();
                        let path=name.to_string().unwrap();
                        CoTaskMemFree(Some(name.0 as *const _));
                        path
                    }).collect::<Vec<_>>()
                })
            };
            CoUninitialize();
            picked
        });
        let start=Instant::now();
        let mut dialog=0isize;
        let mut field=None;
        let mut answer=false;
        while start.elapsed()<Duration::from_secs(30){
            std::thread::sleep(Duration::from_millis(200));
            dialog=0;
            unsafe{EnumWindows(Some(find_dialog),&mut dialog as *mut isize as isize)};
            if dialog==0{continue}
            field=unsafe{identify_window(dialog as HWND)}.map(|f|f.0);
            answer=allows_multiple(dialog as HWND); // waits for the view itself
            // The file view is built a moment after the window appears.
            if field.is_some() && (answer==multiple && multiple || start.elapsed()>Duration::from_secs(5)){break}
        }
        assert_ne!(dialog,0,"Open dialog never appeared");
        let field=field.expect("Open dialog has no file name field");
        assert_eq!(answer,multiple,"selection mode");
        // The companion never writes a list to a single-selection dialog.
        let press=if accepts_count(answer,files.len()) {
            assert!(unsafe{fill(field as HWND,&field_text(&files).unwrap(),true)},
                "the name box did not keep the list");
            IDOK
        } else { IDCANCEL };
        assert_ne!(unsafe{PostMessageW(dialog as HWND,WM_COMMAND,press as usize,0)},0);
        let picked=finish_dialog(shown,dialog);
        std::fs::remove_dir_all(&dir).unwrap();
        if multiple{
            let mut names:Vec<_>=picked.expect("the dialog was cancelled").iter()
                .map(|p|p.rsplit('\\').next().unwrap().to_owned()).collect();
            names.sort();
            assert_eq!(names,["one file.txt","two.txt"]);
        } else { assert!(picked.is_none(),"single-selection dialog submitted"); }
    }
    #[test]
    fn several_files_reach_only_a_multiselect_dialog(){
        isolated("file_assist::windows_dialogs::several_files_reach_only_a_multiselect_dialog", |multiple| {
            unsafe{CoInitializeEx(None,COINIT_MULTITHREADED).ok().unwrap()};
            pick_two(multiple);
            unsafe{CoUninitialize()};
        });
    }
    #[test]
    fn open_and_save_are_recognized_without_a_known_title(){
        isolated("file_assist::windows_dialogs::open_and_save_are_recognized_without_a_known_title", check);
    }
}
