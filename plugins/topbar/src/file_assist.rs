//! Optional companion for standard Open/Save dialogs. Never submits the host
//! dialog. The normal-user helper reads only the file name and file type boxes,
//! and sends back one path.
use std::{path::PathBuf, sync::atomic::{AtomicBool, Ordering::Relaxed}};
use windows_sys::Win32::{Foundation::{HWND, RECT}, UI::WindowsAndMessaging::*};
use winrust_common::{reg, proc};
use winrust_ui::widgets::{browse,picker::{Mode,Choice,CompatFilter}};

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

unsafe fn identify_window(dialog:HWND)->Option<(isize,isize,Mode)>{
    if dialog.is_null() || unsafe{class(dialog)}!="#32770" || unsafe{IsWindowVisible(dialog)}==0 {return None}
    let mut caption=[0u16;128];
    let n=unsafe{GetWindowTextW(dialog,caption.as_mut_ptr(),128)};
    let found=unsafe{scan(dialog)};
    if found.field==0 || found.ambiguous{return None}
    let mode=resolve_mode(&String::from_utf16_lossy(&caption[..n.max(0) as usize]),found.kind?,found.view)?;
    Some((found.field,found.types,mode))
}

unsafe fn identify(dialog:HWND)->Option<Target>{
    let (field,_,mode)=unsafe{identify_window(dialog)}?;
    let mut pid=0;
    let tid=unsafe{GetWindowThreadProcessId(dialog,&mut pid)};
    if pid==0 || tid==0 || pid==std::process::id(){return None}
    let mut owner=0;
    if unsafe{GetWindowThreadProcessId(field as HWND,&mut owner)}!=tid || owner!=pid {return None}
    Some(Target{dialog:dialog as isize,field,pid,tid,mode})
}

/// The extensions of a file type entry such as "Images (*.png;*.jpg)". None:
/// every file, or a label that names no pattern.
fn parse_filter(label:&str)->Option<CompatFilter>{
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
    let types=unsafe{identify_window(dialog)}.map_or(0,|w|w.1);
    let filter=(types!=0).then(||unsafe{window_text(types as HWND)}).and_then(|label|parse_filter(&label));
    let suggested=(t.mode==Mode::Save).then(||unsafe{window_text(t.field as HWND)}).and_then(|text|suggested_name(&text));
    let mut rect:RECT=unsafe{std::mem::zeroed()};
    let over=(unsafe{GetWindowRect(dialog,&mut rect)}!=0).then_some([rect.left,rect.top,rect.right,rect.bottom]);
    let path=match browse::assist(browse::Assist{mode:t.mode,app,suggested,filter,over}){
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
        System::Com::{CoCreateInstance,CoInitializeEx,CoUninitialize,CLSCTX_INPROC_SERVER,COINIT_APARTMENTTHREADED},
        UI::Shell::{Common::COMDLG_FILTERSPEC,FileOpenDialog,FileSaveDialog,IFileDialog},
    };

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
        shown.join().unwrap();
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
    #[test]
    fn open_and_save_are_recognized_without_a_known_title(){
        if std::env::var_os("GITHUB_ACTIONS").is_none(){return}
        check(false);
        check(true);
    }
}
