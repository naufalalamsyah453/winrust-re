//! Explicit opt-in COM dialog adapter. The SDK interfaces are implemented
//! directly; nothing is registered under the Windows system class IDs.
//! The WinRust renderer is used only in the isolated broker executable.
#![allow(non_snake_case)]
use std::{cell::RefCell, ffi::{OsStr,OsString}, os::windows::{ffi::{OsStrExt,OsStringExt},fs::MetadataExt},
    path::{Path,PathBuf,Component,Prefix}, sync::{Arc,Mutex}};
use windows::{
    core::{implement, Error, Result, Ref, GUID, HRESULT, PCWSTR, PWSTR, BOOL, Interface},
    Win32::{
        Foundation::{HWND,E_INVALIDARG,E_NOTIMPL,E_POINTER,E_FAIL,E_OUTOFMEMORY},
        Storage::FileSystem::WIN32_FIND_DATAW,
        System::Com::{CoTaskMemAlloc,CoTaskMemFree,CreateBindCtx,CoCreateInstance,CLSCTX_INPROC_SERVER},
        UI::Shell::{*,Common::{COMDLG_FILTERSPEC,ITEMIDLIST},PropertiesSystem::{IPropertyStore,IPropertyDescriptionList}},
    },
};
use winrust_common::guarded_save::SaveTarget;
use winrust_ui::{core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Canvas,Rect,Align,Font},
    widgets::{caption,look,button::{button,Kind},picker::{Picker,Choice,Mode,CompatFilter}},
    window::{Options,run as run_window,post}};

const CANCELLED:HRESULT=HRESULT(0x800704c7u32 as i32);
const NOT_SUPPORTED:HRESULT=E_NOTIMPL;
const READY:u32=0x8001;
const REVIEW_REPLACE:Id=900;
const REVIEW_BACK:Id=901;
fn err<T>(hr:HRESULT)->Result<T>{Err(Error::from_hresult(hr))}
fn unsupported<T>()->Result<T>{err(NOT_SUPPORTED)}
fn local(path:&Path)->bool{
    path.is_absolute() && matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
}
fn wide(value:&OsStr)->Vec<u16>{value.encode_wide().chain([0]).collect()}
fn allocated(value:&OsStr)->Result<PWSTR>{
    let buf=wide(value);
    let dst=unsafe{CoTaskMemAlloc(buf.len()*2)}.cast::<u16>();
    if dst.is_null(){return err(E_OUTOFMEMORY)}
    unsafe{std::ptr::copy_nonoverlapping(buf.as_ptr(),dst,buf.len())};
    Ok(PWSTR(dst))
}
fn read_string(p:PCWSTR,limit:usize)->Result<String>{
    if p.is_null(){return err(E_POINTER)}
    // COM callers own a valid NUL-terminated UTF-16 buffer for this call.
    for i in 0..=limit{
        if unsafe{*p.0.add(i)}==0{
            return String::from_utf16(unsafe{std::slice::from_raw_parts(p.0,i)}).map_err(|_|Error::from_hresult(E_INVALIDARG))
        }
    }
    err(E_INVALIDARG)
}
fn display_path(item:&IShellItem)->Result<PathBuf>{
    let raw=unsafe{item.GetDisplayName(SIGDN_FILESYSPATH)?};
    if raw.is_null(){return err(E_FAIL)}
    let value=unsafe{OsString::from_wide(raw.as_wide())};
    unsafe{CoTaskMemFree(Some(raw.0.cast()))};
    let path=PathBuf::from(value);
    if !local(&path){return unsupported()}
    Ok(path)
}
fn shell_item(path:&Path,allow_new:bool)->Result<IShellItem>{
    if !local(path){return unsupported()}
    let name=wide(path.as_os_str());
    if path.exists(){return unsafe{SHCreateItemFromParsingName(PCWSTR(name.as_ptr()),None)}}
    if !allow_new||!path.parent().is_some_and(Path::is_dir){return err(E_INVALIDARG)}
    // A proposed save filename need not exist. Bind synthetic filesystem
    // metadata to the shell parser, without creating an empty placeholder.
    let mut find=WIN32_FIND_DATAW::default();
    find.dwFileAttributes=0x80; // FILE_ATTRIBUTE_NORMAL
    let leaf=wide(path.file_name().ok_or_else(||Error::from_hresult(E_INVALIDARG))?);
    if leaf.len()>find.cFileName.len(){return err(E_INVALIDARG)}
    find.cFileName[..leaf.len()].copy_from_slice(&leaf);
    let data:IFileSystemBindData=FindData{data:RefCell::new(find)}.into();
    let context=unsafe{CreateBindCtx(0)?};
    unsafe{
        context.RegisterObjectParam(STR_FILE_SYS_BIND_DATA,&data)?;
        SHCreateItemFromParsingName(PCWSTR(name.as_ptr()),&context)
    }
}
#[implement(IFileSystemBindData)]
struct FindData{data:RefCell<WIN32_FIND_DATAW>}
impl IFileSystemBindData_Impl for FindData_Impl{
    fn SetFindData(&self,p:*const WIN32_FIND_DATAW)->Result<()>{
        let Some(data)=(unsafe{p.as_ref()})else{return err(E_POINTER)};
        *self.data.borrow_mut()=*data;Ok(())
    }
    fn GetFindData(&self,p:*mut WIN32_FIND_DATAW)->Result<()>{
        let Some(data)=(unsafe{p.as_mut()})else{return err(E_POINTER)};
        *data=*self.data.borrow();Ok(())
    }
}
fn shell_array(items:&[IShellItem])->Result<IShellItemArray>{
    if items.is_empty(){return err(E_FAIL)}
    struct Pidls(Vec<*mut ITEMIDLIST>);
    impl Drop for Pidls{fn drop(&mut self){for p in self.0.drain(..){unsafe{CoTaskMemFree(Some(p.cast()))}}}}
    let mut ids=Pidls(Vec::new());
    for item in items{ids.0.push(unsafe{SHGetIDListFromObject(item)?});}
    let ptrs:Vec<*const ITEMIDLIST>=ids.0.iter().map(|p|p.cast_const()).collect();
    unsafe{SHCreateShellItemArrayFromIDLists(&ptrs)}
}
fn extension_valid(s:&str)->bool{!s.is_empty()&&s.len()<=24&&s.bytes().all(|c|c.is_ascii_alphanumeric()||matches!(c,b'_'|b'-'))}
fn parse_filter(label:String,pattern:&str)->Result<CompatFilter>{
    if label.is_empty()||label.chars().any(char::is_control){return err(E_INVALIDARG)}
    let mut extensions=Vec::new();
    for entry in pattern.split(';'){
        let entry=entry.trim();
        if matches!(entry,"*"|"*.*"){
            if pattern.split(';').count()!=1{return unsupported()}
            return Ok(CompatFilter{label,extensions:vec![]})
        }
        let Some(ext)=entry.strip_prefix("*.").filter(|e|extension_valid(e))else{return unsupported()};
        if extensions.len()>=32{return unsupported()}
        extensions.push(ext.to_owned());
    }
    Ok(CompatFilter{label,extensions})
}
fn validate_leaf(s:&str)->bool{
    // No ambiguous filename or path from the client. The shared picker
    // performs its stronger DOS-device/ADS checks when the user accepts.
    !s.contains(['\\','/',':','\0']) && !s.chars().any(char::is_control)
}
#[derive(Clone)]
struct Request{
    save:bool,options:FILEOPENDIALOGOPTIONS,title:String,name:String,extension:String,
    folder:Option<PathBuf>,default_folder:Option<PathBuf>,groups:Vec<CompatFilter>,index:usize,
}
impl Request{
    fn new(save:bool)->Self{
        let options=if save{FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_OVERWRITEPROMPT|FOS_NOREADONLYRETURN}
            else{FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_FILEMUSTEXIST};
        Self{save,options,title:(if save{"Save as"}else{"Open files"}).into(),name:String::new(),extension:String::new(),
            folder:None,default_folder:None,groups:vec![],index:0}
    }
    fn mode(&self)->Mode{if self.save{Mode::Save}else if self.options.0&FOS_PICKFOLDERS.0!=0{Mode::Folder}else{Mode::Open}}
    fn set_options(&mut self,options:FILEOPENDIALOGOPTIONS)->Result<()>{
        let common=FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_NOCHANGEDIR|FOS_DONTADDTORECENT|FOS_NODEREFERENCELINKS;
        let allowed=if self.save{common|FOS_OVERWRITEPROMPT|FOS_NOREADONLYRETURN}else{common|FOS_FILEMUSTEXIST|FOS_ALLOWMULTISELECT|FOS_PICKFOLDERS};
        if options.0&!allowed.0!=0{return unsupported()}
        if options.0&FOS_PICKFOLDERS.0!=0&&options.0&FOS_ALLOWMULTISELECT.0!=0{return unsupported()}
        self.options=options;Ok(())
    }
    fn directory(&self)->Result<PathBuf>{
        let folder=self.folder.clone().or_else(||self.default_folder.clone())
            .or_else(||std::env::var_os("USERPROFILE").map(PathBuf::from)).ok_or_else(||Error::from_hresult(E_FAIL))?;
        if !local(&folder)||!folder.is_dir(){return unsupported()}
        Ok(folder)
    }
}
#[derive(Clone,Debug)]
struct Selection{paths:Vec<PathBuf>,index:usize}
struct Dialog{
    request:RefCell<Request>,
    result:RefCell<Option<Selection>>,
}
impl Dialog{
    fn new(save:bool)->Self{Self{request:RefCell::new(Request::new(save)),result:RefCell::new(None)}}
    fn show(&self,owner:HWND)->Result<()>{
        self.result.borrow_mut().take();
        // The existing standalone renderer owns a message loop. Do not
        // embed it into a foreign window or alter its modality/DPI state.
        if !owner.0.is_null(){return unsupported()}
        let request=self.request.borrow().clone();
        let directory=request.directory()?;
        let result=select_ui(request,directory)?;
        self.accept(result)
    }
    fn accept(&self,selection:Option<Selection>)->Result<()>{
        self.result.borrow_mut().take();
        let Some(result)=selection else{return err(CANCELLED)};
        if result.paths.is_empty()||result.paths.len()>64||result.paths.iter().any(|p|!local(p)){return err(E_INVALIDARG)}
        // Verify all results are representable by real shell items before
        // reporting success. Do not write, open or truncate selected files.
        let request=self.request.borrow();
        if result.index>=request.groups.len().max(1){return err(E_INVALIDARG)}
        if (request.save||request.mode()==Mode::Folder||request.options.0&FOS_ALLOWMULTISELECT.0==0)&&result.paths.len()!=1{return err(E_INVALIDARG)}
        for path in &result.paths{
            let ok=match request.mode(){
                Mode::Save=>SaveTarget::capture(path).is_ok_and(|target|match target{
                    SaveTarget::New(_)=>true,SaveTarget::Existing(_)=>std::fs::metadata(path).is_ok_and(|m|!m.permissions().readonly()),
                }),
                Mode::Open=>std::fs::symlink_metadata(path).is_ok_and(|m|m.is_file()&&m.file_attributes()&0x400==0),
                Mode::Folder=>std::fs::symlink_metadata(path).is_ok_and(|m|m.is_dir()&&m.file_attributes()&0x400==0),
            };
            if !ok{return err(E_INVALIDARG)}
            let _=shell_item(path,request.save)?;
        }
        self.result.replace(Some(result));Ok(())
    }
    fn result(&self)->Result<Selection>{self.result.borrow().clone().ok_or_else(||Error::from_hresult(E_FAIL))}
    fn items(&self)->Result<Vec<IShellItem>>{
        let result=self.result()?;
        let save=self.request.borrow().save;
        result.paths.iter().map(|p|shell_item(p,save)).collect()
    }
    fn set_folder(&self,item:&IShellItem,default:bool)->Result<()>{
        let path=display_path(item)?;
        if !path.is_dir(){return err(E_INVALIDARG)}
        let mut q=self.request.borrow_mut();
        if default{q.default_folder=Some(path)}else{q.folder=Some(path)}Ok(())
    }
}
type PickResult=Arc<Mutex<Option<Selection>>>;
struct DialogWindow{
    request:Request,directory:PathBuf,picker:Option<Picker>,
    result:PickResult,review:Option<(PathBuf,SaveTarget,usize)>,
}
impl DialogWindow{
    fn complete(&mut self,paths:Vec<PathBuf>,index:usize,cx:&mut Cx){
        *self.result.lock().unwrap()=Some(Selection{paths,index});cx.close_window();
    }
    fn choice(&mut self,choice:Choice,cx:&mut Cx){
        let index=self.picker.as_ref().map_or(0,Picker::compatibility_index);
        match choice{
            Choice::Cancel=>cx.close_window(),
            Choice::Save(path)=>match SaveTarget::capture(&path){
                Ok(target@SaveTarget::Existing(_))=>{
                    if std::fs::metadata(&path).is_ok_and(|m|m.permissions().readonly()){cx.toast("This file is read-only.",None);return}
                    self.review=Some((path,target,index));cx.invalidate();
                }
                Ok(SaveTarget::New(_))=>self.complete(vec![path],index,cx),
                Err(_)=>cx.toast("Choose a normal local file or a new name.",None),
            },
            Choice::Open(paths)=>self.complete(paths,index,cx),
            Choice::Folder(path)=>self.complete(vec![path],index,cx),
            Choice::System=>{} // no implicit fallback, even after cancellation
        }
    }
}
impl App for DialogWindow{
    fn title(&self)->String{self.request.title.clone()}
    fn min_size(&self)->(f32,f32){(720.0,560.0)}
    fn caption_height(&self)->f32{38.0}
    fn start(&mut self,hwnd:isize){post(hwnd,READY,0,0);}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg==READY&&self.picker.is_none(){
            let q=&self.request;
            let suggested=(!q.name.is_empty()).then(||Path::new(&q.name));
            self.picker=Some(Picker::compatibility(q.mode(),&self.directory,suggested,&q.title,q.groups.clone(),q.index,&q.extension,
                q.options.0&FOS_ALLOWMULTISELECT.0!=0,cx));cx.invalidate();
        }
    }
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let cap=Rect::new(0.0,0.0,w,38.0);c.fill(cap,0.0,look::MENU_SOLID);
        let right=caption::window_buttons(c,f,cap);
        c.text_fit(&self.request.title,Rect::new(16.0,0.0,(right-28.0).max(1.0),38.0),look::BODY,look::T1,Align::Start);
        if let Some((path,_,_))=&self.review{
            c.text_fit("Replace existing file?",Rect::new(28.0,104.0,w-56.0,42.0),Font::new(23.0,600),look::T1,Align::Start);
            let line=Rect::new(28.0,162.0,w-56.0,40.0);f.item(899,line);f.tip(path.display().to_string());
            c.text_fit(&path.display().to_string(),line,look::BODY,look::T1,Align::Start);
            c.text_fit("The calling application will decide how to write the file.",Rect::new(28.0,212.0,w-56.0,32.0),look::BODY,look::T2,Align::Start);
            button(c,f,REVIEW_BACK,Rect::new(w-236.0,h-56.0,100.0,36.0),"Go back",Kind::Quiet);
            button(c,f,REVIEW_REPLACE,Rect::new(w-128.0,h-56.0,100.0,36.0),"Replace",Kind::Accent);
        }else if let Some(p)=&mut self.picker{p.draw(c,f,Rect::new(16.0,48.0,w-32.0,h-64.0));}
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        if self.review.is_some(){
            if id==REVIEW_REPLACE{
                let (path,stamp,index)=self.review.take().unwrap();
                if SaveTarget::capture(&path).ok()==Some(stamp){self.complete(vec![path],index,cx);}
                else{cx.toast("The target changed. Review it again.",None);cx.invalidate();}
            }else if id==REVIEW_BACK{self.review=None;cx.invalidate();}
        }else if let Some(p)=&mut self.picker{if let Some(choice)=p.click(id,b,cx){self.choice(choice,cx);}}
    }
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if self.review.is_some(){if vk==0x1b{self.review=None;cx.invalidate();}return true}
        if let Some(p)=&mut self.picker{let(used,choice)=p.key(vk,mods,cx);if let Some(choice)=choice{self.choice(choice,cx);}return used}false
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){if b==Button::Left&&self.review.is_none(){if let Some(p)=&mut self.picker{p.down(id,x,cx);}}}
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){if self.review.is_none(){if let Some(p)=&mut self.picker{p.drag(id,x,cx);}}}
    fn release(&mut self,id:Id,_:&mut Cx){if let Some(p)=&mut self.picker{p.release(id);}}
    fn text(&mut self,v:&str,cx:&mut Cx){if self.review.is_none(){if let Some(p)=&mut self.picker{p.text(v,cx);}}}
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){if self.review.is_none(){if let Some(p)=&mut self.picker{p.wheel(dy,cx);}}}
    fn wake(&mut self,cx:&mut Cx){if let Some(p)=&mut self.picker{p.poll(cx);}}
}
fn select_ui(request:Request,directory:PathBuf)->Result<Option<Selection>>{
    let result:PickResult=Arc::new(Mutex::new(None));
    let app=DialogWindow{request,directory,picker:None,result:result.clone(),review:None};
    // Modal compatibility test executable owns its window/thread. No process
    // injection, registry overrides, foreign owner or global IPC server.
    let code=run_window(Box::new(app),Options{class:"WinRustDialogCompat",size:(840.0,620.0),icon:1,place_file:None});
    if code!=0{return err(E_FAIL)}
    let picked=result.lock().unwrap().take();Ok(picked)
}

#[implement(IFileSaveDialog)]
struct SaveDialog{dialog:Dialog}
#[implement(IFileOpenDialog)]
struct OpenDialog{dialog:Dialog}
macro_rules! base_methods{($ty:ident)=>{
    impl IModalWindow_Impl for $ty{
        fn Show(&self,owner:HWND)->Result<()>{self.dialog.show(owner)}
    }
    impl IFileDialog_Impl for $ty{
        fn SetFileTypes(&self,count:u32,ptr:*const COMDLG_FILTERSPEC)->Result<()>{
            if count==0||count>16||ptr.is_null(){return err(E_INVALIDARG)}
            let mut request=self.dialog.request.borrow_mut();
            if !request.groups.is_empty(){return err(E_FAIL)}
            let mut groups=Vec::new();
            for spec in unsafe{std::slice::from_raw_parts(ptr,count as usize)}{
                groups.push(parse_filter(read_string(spec.pszName,128)?,&read_string(spec.pszSpec,1024)?)?);
            }
            request.groups=groups;request.index=0;Ok(())
        }
        fn SetFileTypeIndex(&self,index:u32)->Result<()>{
            let mut q=self.dialog.request.borrow_mut();
            if index==0||index as usize>q.groups.len().max(1){return err(E_INVALIDARG)}
            q.index=index as usize-1;Ok(())
        }
        fn GetFileTypeIndex(&self)->Result<u32>{
            Ok((self.dialog.result.borrow().as_ref().map(|r|r.index).unwrap_or(self.dialog.request.borrow().index)+1) as u32)
        }
        fn Advise(&self,_:Ref<'_,IFileDialogEvents>)->Result<u32>{unsupported()}
        fn Unadvise(&self,_:u32)->Result<()>{unsupported()}
        fn SetOptions(&self,options:FILEOPENDIALOGOPTIONS)->Result<()>{self.dialog.request.borrow_mut().set_options(options)}
        fn GetOptions(&self)->Result<FILEOPENDIALOGOPTIONS>{Ok(self.dialog.request.borrow().options)}
        fn SetDefaultFolder(&self,item:Ref<'_,IShellItem>)->Result<()>{self.dialog.set_folder(item.as_ref().ok_or_else(||Error::from_hresult(E_POINTER))?,true)}
        fn SetFolder(&self,item:Ref<'_,IShellItem>)->Result<()>{self.dialog.set_folder(item.as_ref().ok_or_else(||Error::from_hresult(E_POINTER))?,false)}
        fn GetFolder(&self)->Result<IShellItem>{
            let path=if let Some(r)=self.dialog.result.borrow().as_ref(){
                if self.dialog.request.borrow().mode()==Mode::Folder{r.paths[0].clone()}
                else{r.paths[0].parent().ok_or_else(||Error::from_hresult(E_FAIL))?.to_owned()}
            }else{self.dialog.request.borrow().directory()?};
            shell_item(&path,false)
        }
        fn GetCurrentSelection(&self)->Result<IShellItem>{self.GetResult()}
        fn SetFileName(&self,name:&PCWSTR)->Result<()>{
            let value=read_string(*name,255)?;if !validate_leaf(&value){return err(E_INVALIDARG)}
            self.dialog.request.borrow_mut().name=value;Ok(())
        }
        fn GetFileName(&self)->Result<PWSTR>{
            if let Some(r)=self.dialog.result.borrow().as_ref(){return allocated(r.paths[0].file_name().ok_or_else(||Error::from_hresult(E_FAIL))?)}
            allocated(OsStr::new(&self.dialog.request.borrow().name))
        }
        fn SetTitle(&self,title:&PCWSTR)->Result<()>{
            let value=read_string(*title,128)?;if value.is_empty()||value.chars().any(char::is_control){return err(E_INVALIDARG)}
            self.dialog.request.borrow_mut().title=value;Ok(())
        }
        fn SetOkButtonLabel(&self,_:&PCWSTR)->Result<()>{unsupported()}
        fn SetFileNameLabel(&self,_:&PCWSTR)->Result<()>{unsupported()}
        fn GetResult(&self)->Result<IShellItem>{
            let items=self.dialog.items()?;if items.len()!=1{return err(E_FAIL)}Ok(items.into_iter().next().unwrap())
        }
        fn AddPlace(&self,_:Ref<'_,IShellItem>,_:FDAP)->Result<()>{unsupported()}
        fn SetDefaultExtension(&self,extension:&PCWSTR)->Result<()>{
            let ext=read_string(*extension,24)?;if !ext.is_empty()&&!extension_valid(&ext){return unsupported()}
            self.dialog.request.borrow_mut().extension=ext;Ok(())
        }
        fn Close(&self,_:HRESULT)->Result<()>{unsupported()}
        fn SetClientGuid(&self,_:*const GUID)->Result<()>{unsupported()}
        fn ClearClientData(&self)->Result<()>{self.dialog.result.borrow_mut().take();Ok(())}
        fn SetFilter(&self,_:Ref<'_,IShellItemFilter>)->Result<()>{unsupported()}
    }
};}
base_methods!(SaveDialog_Impl);
base_methods!(OpenDialog_Impl);
impl IFileSaveDialog_Impl for SaveDialog_Impl{
    fn SetSaveAsItem(&self,item:Ref<'_,IShellItem>)->Result<()>{
        let path=display_path(item.as_ref().ok_or_else(||Error::from_hresult(E_POINTER))?)?;
        let name=path.file_name().and_then(OsStr::to_str).ok_or_else(||Error::from_hresult(E_INVALIDARG))?;
        if !validate_leaf(name){return err(E_INVALIDARG)}
        let folder=path.parent().filter(|p|p.is_dir()).ok_or_else(||Error::from_hresult(E_INVALIDARG))?;
        let mut q=self.dialog.request.borrow_mut();q.name=name.into();q.folder=Some(folder.to_owned());Ok(())
    }
    fn SetProperties(&self,_:Ref<'_,IPropertyStore>)->Result<()>{unsupported()}
    fn SetCollectedProperties(&self,_:Ref<'_,IPropertyDescriptionList>,_:BOOL)->Result<()>{unsupported()}
    fn GetProperties(&self)->Result<IPropertyStore>{unsupported()}
    fn ApplyProperties(&self,_:Ref<'_,IShellItem>,_:Ref<'_,IPropertyStore>,_:HWND,_:Ref<'_,IFileOperationProgressSink>)->Result<()>{unsupported()}
}
impl IFileOpenDialog_Impl for OpenDialog_Impl{
    fn GetResults(&self)->Result<IShellItemArray>{shell_array(&self.dialog.items()?)}
    fn GetSelectedItems(&self)->Result<IShellItemArray>{self.GetResults()}
}
/// Explicit caller chooses backend. Native fallback is only selected before
/// displaying anything; cancellation, UI failures and invalid paths never
/// trigger a second dialog automatically.
pub fn save_dialog(winrust:bool)->Result<IFileSaveDialog>{
    if winrust{Ok(SaveDialog{dialog:Dialog::new(true)}.into())}
    else{unsafe{CoCreateInstance(&FileSaveDialog,None,CLSCTX_INPROC_SERVER)}}
}
pub fn open_dialog(winrust:bool)->Result<IFileOpenDialog>{
    if winrust{Ok(OpenDialog{dialog:Dialog::new(false)}.into())}
    else{unsafe{CoCreateInstance(&FileOpenDialog,None,CLSCTX_INPROC_SERVER)}}
}
/// Reapply only pure configuration setters to a fresh OS dialog when an
/// explicit compatibility client encounters an unsupported setter.
pub fn configure_save(winrust:bool,configure:impl Fn(&IFileSaveDialog)->Result<()>)->Result<IFileSaveDialog>{
    let dialog=save_dialog(winrust)?;
    match configure(&dialog){
        Err(e) if winrust&&e.code()==NOT_SUPPORTED=>{let fallback=save_dialog(false)?;configure(&fallback)?;Ok(fallback)}
        Err(e)=>Err(e),Ok(())=>Ok(dialog)
    }
}
pub fn configure_open(winrust:bool,configure:impl Fn(&IFileOpenDialog)->Result<()>)->Result<IFileOpenDialog>{
    let dialog=open_dialog(winrust)?;
    match configure(&dialog){
        Err(e) if winrust&&e.code()==NOT_SUPPORTED=>{let fallback=open_dialog(false)?;configure(&fallback)?;Ok(fallback)}
        Err(e)=>Err(e),Ok(())=>Ok(dialog)
    }
}
pub fn item_path(item:&IShellItem)->Result<PathBuf>{display_path(item)}
pub fn file_item(path:&Path)->Result<IShellItem>{shell_item(path,false)}
pub fn cancelled(error:&Error)->bool{error.code()==CANCELLED}

#[cfg(test)]
mod tests{
    use super::*;
    use windows::{core::w,Win32::System::Com::{CoInitializeEx,CoUninitialize,COINIT_APARTMENTTHREADED}};
    struct Apartment;
    impl Apartment{fn enter()->Self{unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok().unwrap()}Self}}
    impl Drop for Apartment{fn drop(&mut self){unsafe{CoUninitialize()}}}
    #[test]fn real_com_interfaces_and_setters(){
        let _com=Apartment::enter();
        let save=save_dialog(true).unwrap();
        assert!(save.cast::<IFileDialog>().is_ok());assert!(save.cast::<IFileOpenDialog>().is_err());
        let filters=[COMDLG_FILTERSPEC{pszName:w!("Images"),pszSpec:w!("*.jpg;*.png")},COMDLG_FILTERSPEC{pszName:w!("All files"),pszSpec:w!("*.*")}];
        unsafe{
            save.SetFileTypes(&filters).unwrap();save.SetFileTypeIndex(2).unwrap();
            assert_eq!(save.GetFileTypeIndex().unwrap(),2);
            assert!(save.SetFileTypeIndex(0).is_err());
            save.SetFileName(w!("report")).unwrap();save.SetDefaultExtension(w!("txt")).unwrap();
            let value=save.GetFileName().unwrap();assert_eq!(value.to_string().unwrap(),"report");CoTaskMemFree(Some(value.0.cast()));
            assert!(save.GetResult().is_err());assert_eq!(save.SetOptions(FOS_PICKFOLDERS).unwrap_err().code(),NOT_SUPPORTED);
        }
        assert!(open_dialog(true).unwrap().cast::<IFileSaveDialog>().is_err());
    }
    #[test]fn explicit_configure_fallback_does_not_display_anything(){
        let _com=Apartment::enter();
        let attempts=std::cell::Cell::new(0);
        let d=configure_save(true,|dialog|{attempts.set(attempts.get()+1);unsafe{dialog.SetOkButtonLabel(w!("Choose"))}}).unwrap();
        assert_eq!(attempts.get(),2);assert!(unsafe{d.GetResult()}.is_err());
    }
    #[test]fn filters_and_selection_contract(){
        assert_eq!(parse_filter("Images".into(),"*.jpeg;*.png").unwrap().extensions,vec!["jpeg","png"]);
        assert!(parse_filter("Bad pattern".into(),"foo?.txt").is_err());
        assert!(parse_filter("All".into(),"*.*").unwrap().extensions.is_empty());
        let mut q=Request::new(false);
        assert!(q.set_options(FOS_PICKFOLDERS|FOS_ALLOWMULTISELECT).is_err());
        q.set_options(FOS_PICKFOLDERS|FOS_FORCEFILESYSTEM).unwrap();assert_eq!(q.mode(),Mode::Folder);
        let dialog=Dialog::new(true);assert_eq!(dialog.accept(None).unwrap_err().code(),CANCELLED);
        assert!(dialog.result().is_err());
    }
    #[test]fn real_shell_result_without_creating_save_file(){
        let _com=Apartment::enter();
        let folder=std::env::temp_dir().join(format!("wr-com-dialog-{}",std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let save=folder.join("proposed.txt");let a=folder.join("a.txt");let b=folder.join("b.txt");
        assert!(!save.exists());std::fs::write(&a,b"a").unwrap();std::fs::write(&b,b"b").unwrap();
        let d=Dialog::new(true);d.accept(Some(Selection{paths:vec![save.clone()],index:0})).unwrap();
        let com:IFileSaveDialog=SaveDialog{dialog:d}.into();
        let selected=display_path(&unsafe{com.GetResult().unwrap()}).unwrap();
        assert!(selected.as_os_str().eq_ignore_ascii_case(save.as_os_str()));assert!(!save.exists());
        let o=Dialog::new(false);o.request.borrow_mut().set_options(FOS_FORCEFILESYSTEM|FOS_ALLOWMULTISELECT).unwrap();
        o.accept(Some(Selection{paths:vec![a,b],index:0})).unwrap();
        let com:IFileOpenDialog=OpenDialog{dialog:o}.into();
        let array=unsafe{com.GetResults().unwrap()};assert_eq!(unsafe{array.GetCount().unwrap()},2);
        let d=Dialog::new(false);assert_eq!(d.accept(None).unwrap_err().code(),CANCELLED);assert!(d.items().is_err());
        std::fs::remove_dir_all(folder).unwrap();
    }
}

// One request per process. All untrusted strings are length checked before UI.
fn decode_request(input:&str)->Result<Request>{
    if input.len()>65536 || input.chars().any(|c|c.is_control()&&c!='\n'){return err(E_INVALIDARG)}
    let fields:Vec<_>=input.split_terminator('\n').collect();
    if fields.len()<6 || fields.len()>38 || fields.len()%2!=0{return err(E_INVALIDARG)}
    let mut q=Request::new(fields[0]=="save");
    match fields[0]{
        "save"|"open"=>{},
        "multiple"=>q.options|=FOS_ALLOWMULTISELECT,
        "folder" if fields.len()==6=>q.set_options(FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_PICKFOLDERS)?,
        _=>return err(E_INVALIDARG)
    }
    if fields[1].is_empty() || fields[1].encode_utf16().count()>128{return err(E_INVALIDARG)}
    q.title=fields[1].into();
    if !fields[2].is_empty(){
        let dir=PathBuf::from(fields[2]);
        if !local(&dir)||dir.components().any(|c|matches!(c,Component::ParentDir)){return err(E_INVALIDARG)}
        q.folder=Some(dir);
    }
    if !fields[3].is_empty(){
        if q.mode()==Mode::Folder || fields[3].encode_utf16().count()>255 || !validate_leaf(fields[3]){return err(E_INVALIDARG)}
        q.name=fields[3].into();
    }
    if !fields[4].is_empty(){
        if !q.save || !extension_valid(fields[4]){return err(E_INVALIDARG)}
        q.extension=fields[4].into();
    }
    for pair in fields[6..].chunks_exact(2){
        if pair[0].len()>128 || pair[1].len()>1024{return err(E_INVALIDARG)}
        q.groups.push(parse_filter(pair[0].into(),pair[1])?);
    }
    let Ok(index)=fields[5].parse::<usize>() else{return err(E_INVALIDARG)};
    if index==0||index>q.groups.len().max(1){return err(E_INVALIDARG)}
    q.index=index-1;
    Ok(q)
}

pub fn broker(validate_only:bool)->Result<()>{
    use std::io::Read;
    let mut input=String::new();
    std::io::stdin().take(65537).read_to_string(&mut input).map_err(|_|Error::from_hresult(E_INVALIDARG))?;
    let request=decode_request(&input)?;
    if validate_only {
        println!("VALID {} {}",request.index+1,request.groups.len());
        return Ok(())
    }
    let dialog=Dialog::new(request.save);
    dialog.request.replace(request);
    if let Err(e)=dialog.show(HWND::default()){
        if cancelled(&e){println!("CANCEL");return Ok(())}
        return Err(e)
    }
    let result=dialog.result()?;
    let mut out=format!("OK {} {}\n",result.index+1,result.paths.len());
    for path in result.paths{
        let Some(s)=path.to_str().filter(|s|!s.chars().any(char::is_control)) else{return err(E_INVALIDARG)};
        out.push_str(s);out.push('\n');
    }
    print!("{out}");
    Ok(())
}

#[test]
fn broker_contract(){
    let q=decode_request("save\nSave report\n\nrésumé\ntxt\n2\nImages\n*.gif;*.png\nText\n*.txt\n").unwrap();
    assert_eq!(q.index,1);assert_eq!(q.name,"résumé");
    assert!(decode_request("multiple\nOpen\n\n\n\n1\n").unwrap().options.0&FOS_ALLOWMULTISELECT.0!=0);
    assert!(decode_request("folder\nFolder\n\n\n\n1\n").unwrap().mode()==Mode::Folder);
    for bad in ["","open\nOpen\n\n\n\n0\n","save\nSave\n\n../x\ntxt\n1\n","open\nOpen\n\n\n\n1\nBad\n*.exe;*.*\n","folder\nFolder\n\n\n\n1\nA\n*.txt\n"]{
        assert!(decode_request(bad).is_err());
    }
}
