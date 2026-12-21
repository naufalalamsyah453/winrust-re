//! Optional companion for standard Open/Save dialogs. Never submit the host
//! dialog or read text from its fields. Only the normal-user helper sends a path.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
use winrust_common::{reg, proc};
use winrust_ui::widgets::{browse,picker::{Mode,Choice}};

const PREF:&str="AssistFileDialogs";
static ENABLED:AtomicBool=AtomicBool::new(false);
static ACTIVE:AtomicBool=AtomicBool::new(false);
thread_local! { static LAST:std::cell::Cell<Option<Target>>=const { std::cell::Cell::new(None) }; }
fn key()->String{reg::user_path(r"HKCU\Software\WinRust\Topbar")}
pub fn init(){ENABLED.store(reg::get_dword(&key(),PREF)==Some(1),Relaxed);}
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
unsafe extern "system" fn find_edit(h:HWND,data:isize)->i32{
    if class(h)!="Edit" || IsWindowVisible(h)==0 || GetWindowLongW(h,GWL_STYLE) & (0x20|0x800)!=0 {return 1}
    // edt1 or the editable filename combobox (cmb13). Never address the search box.
    let parent=GetParent(h);
    let combo=class(parent)=="ComboBox" && (GetDlgCtrlID(parent)==1148 ||
        matches!(class(GetParent(parent)).as_str(),"FileNameControlHost"|"ComboBoxEx32") &&
        (GetDlgCtrlID(GetParent(parent))==1148 || class(GetParent(parent))=="FileNameControlHost"));
    if combo || (GetDlgCtrlID(h)==1152 && class(parent)=="#32770"){
        let found=&mut *(data as *mut isize);
        if *found!=0{*found=0;return 0}
        *found=h as isize;
    }
    1
}
unsafe fn identify(dialog:HWND)->Option<Target>{
    if dialog.is_null() || class(dialog)!="#32770" || IsWindowVisible(dialog)==0 {return None}
    let mut caption=[0u16;128];
    let n=GetWindowTextW(dialog,caption.as_mut_ptr(),128);
    let mode=mode(&String::from_utf16_lossy(&caption[..n.max(0) as usize]))?;
    let mut pid=0;
    let tid=GetWindowThreadProcessId(dialog,&mut pid);
    if pid==0 || tid==0 || pid==std::process::id(){return None}
    let mut field=0isize;
    EnumChildWindows(dialog,Some(find_edit),&mut field as *mut isize as isize);
    let mut owner=0;
    if field==0 || GetWindowThreadProcessId(field as HWND,&mut owner)!=tid || owner!=pid {return None}
    Some(Target{dialog:dialog as isize,field,pid,tid,mode})
}

pub fn tick(){
    if !enabled() || ACTIVE.load(Relaxed){return}
    let fg=unsafe{GetForegroundWindow()};
    if let Some(last)=LAST.get(){
        if unsafe{IsWindow(last.dialog as HWND)}!=0 {if last.dialog==fg as isize && unsafe{identify(fg)}==Some(last){return}}
        else{LAST.set(None)}
    }
    let Some(t)=(unsafe{identify(fg)}) else{return};
    LAST.set(Some(t));
    ACTIVE.store(true,Relaxed);
    if std::thread::Builder::new().name("dialog-assist".into()).spawn(move||{
        struct Reset;
        impl Drop for Reset{fn drop(&mut self){ACTIVE.store(false,Relaxed);}}
        let _reset=Reset;
        let Ok(exe)=std::env::current_exe() else{return};
        if let Ok(child)=proc::spawn_as_user(&exe,&["--assist-file".into(),t.dialog.to_string(),t.pid.to_string()]){
            unsafe{AllowSetForegroundWindow(child.pid());}
            let _=child.wait_for(u32::MAX);
        }
    }).is_err(){ACTIVE.store(false,Relaxed);}
}

pub fn assist(){
    if proc::elevated() || reg::get_dword(&key(),PREF)!=Some(1){return}
    let dialog=unsafe{GetForegroundWindow()};
    let Some(t)=(unsafe{identify(dialog)}) else{return};
    if std::env::args().nth(2)!=Some(t.dialog.to_string()) || std::env::args().nth(3)!=Some(t.pid.to_string()){return}
    let Some(app)=proc::exe_name(t.pid) else{return};
    let path=match browse::assist(t.mode,app){
        Choice::Open(mut paths) if t.mode==Mode::Open && paths.len()==1=>paths.remove(0),
        Choice::Folder(path) if t.mode==Mode::Folder=>path,
        Choice::Save(path) if t.mode==Mode::Save=>path,
        _=>return
    };
    let wide=winrust_common::wide_os(&path);
    if !path.is_absolute() || reg::get_dword(&key(),PREF)!=Some(1){return}
    unsafe{
        if identify(dialog)!=Some(t){return}
        let mut result=0usize;
        if SendMessageTimeoutW(t.field as HWND,WM_SETTEXT,0,wide.as_ptr() as isize,SMTO_ABORTIFHUNG|SMTO_BLOCK,750,&mut result)==0 || result==0{
            MessageBoxW(dialog,winrust_common::wide("This application did not accept the path. Use its original dialog.").as_ptr(),winrust_common::wide("WinRust Explorer").as_ptr(),MB_OK|MB_ICONINFORMATION);
        }
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn only_recognized_file_titles(){
        assert_eq!(mode("File Upload"),Some(Mode::Open));
        assert_eq!(mode("Simpan Gambar Sebagai"),Some(Mode::Save));
        assert_eq!(mode("Select Folder"),Some(Mode::Folder));
        for s in ["Open with","Save password","Run","", "File Upload - preferences"]{assert_eq!(mode(s),None)}
    }
}
