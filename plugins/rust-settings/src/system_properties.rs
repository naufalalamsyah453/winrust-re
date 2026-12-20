//! System Properties, using the same Rust/Direct2D host as Settings.
//! Native system queries and explicit, permission-checked settings changes.
use std::path::PathBuf;
use winrust_common::{reg,wide};
use winrust_ui::{anim::now_ms,core::App,frame::{Button,Cx,Frame,Id,Mods},gfx::{Align,Canvas,Font,Rect},widgets::{button::{button,Kind},field,field_model::{Ev,TextField},look,overlay::Dialog},window::{Options,run as run_window,quit}};
type Rows=Vec<(String,String)>;
const TABS:[&str;5]=["Computer name","Hardware","Advanced","System protection","Remote access"];
const NAV:[&str;5]=["Computer","Hardware","Advanced","Protection","Remote"];
const TAB_HELP:[&str;5]=["Identify this PC and change its name.","Review the devices and hardware in this PC.","Review performance settings and edit environment variables.","Review restore policy and request a restore point.","Review settings for connecting to this PC from another device."];
const KEYS:[&str;5]=["computer","hardware","advanced","protection","remote"];
const TAB:Id=40; const CLOSE:Id=10;const COPY:Id=11;const REFRESH:Id=12;const ADMIN:Id=13;
const ACTION:Id=14;const ENV:Id=15;const BACK:Id=16;const USER:Id=17;const SYSTEM:Id=18;
const NAME:Id=60;const VALUE:Id=62;const SAVE:Id=64;const DELETE:Id=65;const TYPE:Id=66;
const PREV:Id=67;const NEXT:Id=68;const FIRST:Id=100;const PAGE:usize=5;
const RESTORE_DONE:u32=0x8000+72;
const ENV_REVIEW:u32=7801;
const MAX_ENV_BYTES:usize=65536;
const NT:&str=r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
const TS:&str=r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server";
const MM:&str=r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
fn row(k:&str,v:impl Into<String>)->(String,String){(k.into(),v.into())}
fn text(k:&str,n:&str)->String{reg::get_text(k,n).unwrap_or("Unavailable".into())}
fn dword(k:&str,n:&str)->String{reg::get_dword(k,n).map_or("Not configured".into(),|v|v.to_string())}
fn flag(k:&str,n:&str,on:u32)->String{reg::get_dword(k,n).map_or("Not configured".into(),|v|if v==on{"Enabled".into()}else{"Disabled".into()})}
fn restriction(value:Option<u32>)->String{
    match value{Some(1)=>"Blocked by policy".into(),Some(0)=>"Not blocked by this policy".into(),None=>"No policy value".into(),Some(n)=>format!("Unknown policy value ({n})")}
}
fn multi(k:&str,n:&str)->String{
    reg::values(k).into_iter().find(|(name,_,_)|name.eq_ignore_ascii_case(n)).map(|(_,ty,b)|{
        if ty==7{let w:Vec<u16>=b.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect();String::from_utf16_lossy(&w).split('\0').filter(|s|!s.is_empty()).collect::<Vec<_>>().join("; ")}
        else{reg::text(ty,&b).unwrap_or("Unavailable".into())}
    }).unwrap_or("Not configured".into())
}
fn computer()->String{
    use windows_sys::Win32::System::SystemInformation::GetComputerNameExW;
    let mut b=[0u16;260];let mut n=b.len() as u32;
    if unsafe{GetComputerNameExW(0,b.as_mut_ptr(),&mut n)}==0{"Unavailable".into()}else{String::from_utf16_lossy(&b[..n as usize])}
}
fn membership()->String{
    #[link(name="netapi32")] unsafe extern "system" {fn NetGetJoinInformation(server:*const u16,name:*mut *mut u16,kind:*mut i32)->u32;fn NetApiBufferFree(p:*mut std::ffi::c_void)->u32;}
    let mut p=std::ptr::null_mut();let mut k=0;
    unsafe{
        if NetGetJoinInformation(std::ptr::null(),&mut p,&mut k)!=0||p.is_null(){return "Unavailable".into()}
        let mut n=0;while *p.add(n)!=0{n+=1}
        let name=String::from_utf16_lossy(std::slice::from_raw_parts(p,n));let _=NetApiBufferFree(p.cast());
        format!("{}: {name}",match k{2=>"Workgroup",3=>"Domain",1=>"Unjoined",_=>"Unknown"})
    }
}
fn start_plugin(name:&str,args:&[String])->bool{
    let Some(p)=std::env::var_os("ProgramFiles").map(PathBuf::from).map(|p|p.join(name).join(format!("{name}.exe")))else{return false};
    p.is_file()&&winrust_common::proc::spawn_as_user(&p,args).is_ok()
}
fn start_admin(tab:&str)->bool{
    use windows_sys::Win32::UI::{Shell::ShellExecuteW,WindowsAndMessaging::SW_SHOWNORMAL};
    let Ok(exe)=std::env::current_exe()else{return false};
    let params=wide(&format!("--system-properties {tab}"));
    unsafe{ShellExecuteW(std::ptr::null_mut(),wide("runas").as_ptr(),wide(&exe.to_string_lossy()).as_ptr(),params.as_ptr(),std::ptr::null(),SW_SHOWNORMAL) as isize>32}
}
fn create_restore()->Result<String,String>{
    use windows_sys::Win32::System::Restore::{RESTOREPOINTINFOW,STATEMGRSTATUS,SRSetRestorePointW};
    let mut rp:RESTOREPOINTINFOW=unsafe{std::mem::zeroed()};
    let mut st:STATEMGRSTATUS=unsafe{std::mem::zeroed()};
    rp.dwEventType=100; // BEGIN_SYSTEM_CHANGE
    rp.dwRestorePtType=12; // MODIFY_SETTINGS
    let desc=wide("WinRust manual restore point");
    // RESTOREPOINTINFOW is packed: construct the array separately, then assign by value.
    let mut description=[0u16;256];description[..desc.len()].copy_from_slice(&desc);rp.szDescription=description;
    if unsafe{SRSetRestorePointW(&rp,&mut st)}==0||st.nStatus!=0{let rc=st.nStatus;return Err(format!("System Restore request failed (code {rc})."))}
    rp.dwEventType=101;rp.llSequenceNumber=st.llSequenceNumber;
    if unsafe{SRSetRestorePointW(&rp,&mut st)}==0||st.nStatus!=0{let rc=st.nStatus;return Err(format!("Could not finish restore-point request (code {rc})."))}
    Ok("Windows accepted the restore-point request. Its frequency policy may reuse a recent point.".into())
}

#[derive(Clone)]struct Var{name:String,value:String,expand:bool}
fn env_key(system:bool)->&'static str{if system{r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment"}else{r"HKCU\Environment"}}
fn vars(system:bool)->Vec<Var>{
    let mut v:Vec<_>=reg::values(env_key(system)).into_iter().filter_map(|(name,ty,b)|Some(Var{name,value:reg::text(ty,&b)?,expand:ty==2})).filter(|v|!v.name.is_empty()).collect();
    v.sort_by_key(|v|v.name.to_lowercase());v
}
fn valid_var(name:&str)->bool{!name.trim().is_empty()&&name.len()<=255&&!name.contains(['=','\\'])&&!name.chars().any(char::is_control)}

#[derive(Clone, Debug, PartialEq, Eq)]
struct StoredVar { ty:u32, bytes:Vec<u8> }

impl StoredVar {
    fn decode(&self)->Result<String,String>{
        if !matches!(self.ty,1|2)||self.bytes.len()<2||self.bytes.len()>MAX_ENV_BYTES||self.bytes.len()%2!=0 {
            return Err("Existing value has an unsupported type or size; no change made.".into());
        }
        let words:Vec<u16>=self.bytes.chunks_exact(2).map(|c|u16::from_le_bytes([c[0],c[1]])).collect();
        let Some((&0,body))=words.split_last() else {return Err("Existing value is not a terminated string; no change made.".into())};
        if body.contains(&0){return Err("Existing value contains embedded nulls; no change made.".into())}
        String::from_utf16(body).map_err(|_|"Existing value has invalid UTF-16; no change made.".into())
    }
    fn expand(&self)->bool{self.ty==2}
}

fn read_var(system:bool,name:&str)->Result<Option<StoredVar>,String>{
    use windows_sys::Win32::{Foundation::ERROR_FILE_NOT_FOUND,System::Registry::*};
    let(root,sub)=if system{(HKEY_LOCAL_MACHINE,r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")}else{(HKEY_CURRENT_USER,"Environment")};
    let (sub,name)=(wide(sub),wide(name));
    let mut handle=std::ptr::null_mut();
    let code=unsafe{RegOpenKeyExW(root,sub.as_ptr(),0,KEY_QUERY_VALUE,&mut handle)};
    if code!=0{return Err(format!("Cannot read the selected environment scope (Windows error {code})."))}
    struct Key(HKEY);
    impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
    let handle=Key(handle);
    let(mut ty,mut len)=(0u32,0u32);
    let code=unsafe{RegQueryValueExW(handle.0,name.as_ptr(),std::ptr::null(),&mut ty,std::ptr::null_mut(),&mut len)};
    if code==ERROR_FILE_NOT_FOUND{return Ok(None)}
    if code!=0{return Err(format!("Cannot read the existing variable (Windows error {code})."))}
    if !matches!(ty,1|2)||len as usize>MAX_ENV_BYTES||len<2||len%2!=0{return Err("Existing variable is not a supported bounded string; no change made.".into())}
    let(mut actual_ty,mut actual_len)=(0u32,len);
    let mut bytes=vec![0u8;len as usize];
    let code=unsafe{RegQueryValueExW(handle.0,name.as_ptr(),std::ptr::null(),&mut actual_ty,bytes.as_mut_ptr(),&mut actual_len)};
    if code!=0||actual_ty!=ty||actual_len!=len{return Err("Variable changed or became unreadable while reading. Refresh and try again.".into())}
    let value=StoredVar{ty,bytes};
    value.decode()?;
    Ok(Some(value))
}

#[derive(Clone,Debug,PartialEq,Eq)]
enum VarChange { Set{value:String,expand:bool}, Delete }

#[derive(Clone,Debug,PartialEq,Eq)]
struct EnvReview { system:bool, name:String, before:Option<StoredVar>, change:VarChange }

fn value_preview(value:&str,expand:bool)->String{
    let mut preview=String::new();
    for ch in value.chars(){
        let escaped=ch.escape_debug().to_string();
        if preview.len()+escaped.len()>72{preview.push_str("… (shortened)");break}
        preview.push_str(&escaped);
    }
    if value.is_empty(){preview.push_str("(empty)");}
    format!("{}: {preview}",if expand{"Expand references"}else{"Literal text"})
}

impl EnvReview{
    fn dialog(&self)->Result<Dialog,String>{
        let old=match &self.before{Some(v)=>value_preview(&v.decode()?,v.expand()),None=>"(new variable)".into()};
        let (title,action,new)=match &self.change{
            VarChange::Set{value,expand}=>("Review environment change","Apply change",value_preview(value,*expand)),
            VarChange::Delete=>("Delete environment variable?","Delete variable","(remove variable)".into()),
        };
        let scope=if self.system{"All users (system)"}else{"Account running this window"};
        let name=self.name.chars().flat_map(|ch|ch.escape_debug()).collect::<String>();
        if name.len()>256{return Err("Variable name is too long to review safely in this dialog.".into())}
        let text=format!("Scope: {scope}\nVariable: \"{name}\"\nCurrent: {old}\nProposed: {new}\nConfirm only if this is the intended variable. Long values are shortened here; the proposed full value remains in the editor.");
        let mut dialog=Dialog::new(title,text,&["Cancel",action]);
        dialog.width=500.0;
        dialog.danger=true; // Cancel initially focused; stray Enter cannot apply.
        Ok(dialog)
    }

    fn still_current(&self,system:bool,current:&Option<StoredVar>)->bool{
        self.system==system && &self.before==current
    }
}

fn confirmed_review(review:Option<EnvReview>,choice:usize,env:bool,system:bool)->Option<EnvReview>{
    review.filter(|r|choice==1&&env&&r.system==system)
}
fn edit_var(review:&EnvReview)->Result<(),String>{
    let system=review.system;let name=&review.name;
    let value=match &review.change{VarChange::Set{value,expand}=>Some((value.as_str(),*expand)),VarChange::Delete=>None};
    use windows_sys::Win32::System::Registry::*;
    if !valid_var(name){return Err("Enter a valid variable name.".into())}
    if system&&!winrust_common::proc::elevated(){return Err("System variables require administrator rights.".into())}
    let current=read_var(system,name)?;
    if !review.still_current(system,&current){return Err("Variable changed after review. Refresh and review again; no change made.".into())}
    // Registry value reads and writes are separate operations, not atomic CAS.
    // Refuse observed changes and unsupported types; recheck as close as possible.
    let(root,key)=if system{(HKEY_LOCAL_MACHINE,r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")}else{(HKEY_CURRENT_USER,"Environment")};
    let (key,name)=(wide(key),wide(name));
    let code=unsafe{match value{
        Some((s,expand))=>{
            if s.contains('\0')||s.encode_utf16().count()>32766{return Err("Variable value is too long or invalid.".into())}
            let w=wide(s);RegSetKeyValueW(root,key.as_ptr(),name.as_ptr(),if expand{REG_EXPAND_SZ}else{REG_SZ},w.as_ptr().cast(),(w.len()*2) as u32)
        }
        None=>RegDeleteKeyValueW(root,key.as_ptr(),name.as_ptr())
    }};
    if code!=0{return Err(format!("Registry operation failed (Windows error {code})."))}
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW,HWND_BROADCAST,WM_SETTINGCHANGE,SMTO_ABORTIFHUNG};
    let env=wide("Environment");let mut result=0;
    unsafe{SendMessageTimeoutW(HWND_BROADCAST,WM_SETTINGCHANGE,0,env.as_ptr() as isize,SMTO_ABORTIFHUNG,200,&mut result);}
    Ok(())
}
struct SystemProps{
    tab:usize,rows:Rows,env:bool,system:bool,vars:Vec<Var>,page:usize,name:TextField,value:TextField,rename:TextField,expand:bool,env_review:Option<EnvReview>,restoring:bool,
}
impl SystemProps{
    fn new(key:&str)->Self{
        let mut p=Self::unloaded(KEYS.iter().position(|&t|t==key).unwrap_or(if key=="environment" {2} else {0}));
        p.rename.set_text(&computer());if key=="environment"{p.switch_env(true);}else{p.refresh();}p
    }
    fn unloaded(tab:usize)->Self{
        Self{tab,rows:Vec::new(),env:false,system:false,vars:Vec::new(),page:0,name:TextField::default(),value:TextField::default(),rename:TextField::default(),expand:false,env_review:None,restoring:false}
    }
    fn refresh(&mut self){
        self.rows=match self.tab{
            0=>{let a=crate::sysx::about_info();vec![row("Computer name",computer()),row("Membership",membership()),row("Pending name",a.pc_pending.unwrap_or("No pending rename".into())),row("Windows edition",text(NT,"ProductName")),row("Version",text(NT,"DisplayVersion")),row("OS build",a.build),row("System type",a.sys_type)]},
            1=>{let a=crate::sysx::about_info();vec![row("Processor",a.cpu),row("Installed memory",a.ram),row("System type",a.sys_type),row("Graphics adapters",a.gpus.join(", ")),row("WinRust version",a.winrust)]},
            2=>vec![row("Visual effects mode",match reg::get_dword(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects","VisualFXSetting"){Some(1)=>"Best appearance",Some(2)=>"Best performance",Some(3)=>"Custom",_=>"Windows chooses / not configured"}),row("Paging files",multi(MM,"PagingFiles")),row("Processor scheduling (raw)",dword(r"HKLM\SYSTEM\CurrentControlSet\Control\PriorityControl","Win32PrioritySeparation")),row("Crash dump setting (raw)",dword(r"HKLM\SYSTEM\CurrentControlSet\Control\CrashControl","CrashDumpEnabled")),row("User profile",std::env::var("USERPROFILE").unwrap_or_default()),row("Environment","Edit user or system variables below.")],
            3=>vec![row("System drive",std::env::var("SystemDrive").unwrap_or_default()),row("System Restore policy",restriction(reg::get_dword(r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore","DisableSR"))),row("Protection settings policy",restriction(reg::get_dword(r"HKLM\SOFTWARE\Policies\Microsoft\Windows NT\SystemRestore","DisableConfig"))),row("Restore interval (min)",dword(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore","SystemRestorePointCreationFrequency")),row("Volume protection","Not checked; restore points not listed.")],
            _=>vec![row("Allow Remote Desktop",flag(TS,"fDenyTSConnections",0)),row("Sign-in before session (NLA)",flag(&format!(r"{TS}\WinStations\RDP-Tcp"),"UserAuthentication",1)),row("RDP port",dword(&format!(r"{TS}\WinStations\RDP-Tcp"),"PortNumber")),row("Allow Remote Assistance",flag(&format!(r"{TS}\Remote Assistance"),"fAllowToGetHelp",1)),row("Windows edition",text(NT,"ProductName")),row("Note","These registry settings do not prove firewall reachability or edition support.")],
        };
        if self.env{self.vars=vars(self.system);self.page=self.page.min(self.vars.len().div_ceil(PAGE).max(1)-1)}
    }
    fn switch_env(&mut self,system:bool){self.env=true;self.system=system;self.page=0;self.name.set_text("");self.value.set_text("");self.expand=false;self.env_review=None;self.refresh();}
    fn review_env(&mut self,delete:bool,cx:&mut Cx){
        if !self.env||self.env_review.is_some(){return}
        let name=self.name.text.clone();
        if !valid_var(&name){cx.toast("Enter or select a valid variable name.",None);return}
        if self.system&&!winrust_common::proc::elevated(){cx.toast("System variables require administrator rights.",None);return}
        let before=match read_var(self.system,&name){Ok(v)=>v,Err(e)=>{cx.toast(e,None);return}};
        if delete&&before.is_none(){cx.toast("Variable does not exist. Refresh the list.",None);return}
        let change=if delete{VarChange::Delete}else{
            let value=self.value.text.clone();
            if value.contains('\0')||value.encode_utf16().count()>32766{cx.toast("Variable value is too long or invalid.",None);return}
            VarChange::Set{value,expand:self.expand}
        };
        let review=EnvReview{system:self.system,name,before,change};
        match review.dialog(){
            Ok(dialog)=>{self.env_review=Some(review);cx.dialog(ENV_REVIEW,dialog);}
            Err(e)=>cx.toast(e,None),
        }
    }
    fn paint_env(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>,w:f32,h:f32){
        button(c,f,BACK,Rect::new(20.0,60.0,88.0,32.0),"Back",Kind::Quiet);
        c.text_fit("Environment variables",Rect::new(120.0,52.0,w-140.0,28.0),Font::new(20.0,600),look::T1,Align::Start);
        c.text_fit(if self.system{"Applies to all users; administrator access required."}else{"Applies to the account running this window."},Rect::new(120.0,80.0,w-140.0,20.0),Font::new(12.0,400),look::T2,Align::Start);
        button(c,f,USER,Rect::new(20.0,102.0,150.0,32.0),"Current user",if !self.system{Kind::Accent}else{Kind::Quiet});
        button(c,f,SYSTEM,Rect::new(178.0,102.0,150.0,32.0),"All users",if self.system{Kind::Accent}else{Kind::Quiet});
        if self.system&&!winrust_common::proc::elevated(){button(c,f,ADMIN,Rect::new(w-166.0,102.0,146.0,32.0),"Run as admin",Kind::Quiet);}
        c.fill(Rect::new(16.0,148.0,w-32.0,196.0),12.0,look::CARD);
        for(i,v)in self.vars.iter().skip(self.page*PAGE).take(PAGE).enumerate(){
            let r=Rect::new(20.0,152.0+i as f32*38.0,w-40.0,35.0);let hot=f.focusable(FIRST+i as Id,r);f.hand();
            c.fill(r,6.0,look::T1.alpha(if self.name.text.eq_ignore_ascii_case(&v.name){0.12}else{0.04*hot.hover}));
            c.text_fit(&v.name,Rect::new(28.0,r.y,w*0.29,r.h),look::BODY,look::T1,Align::Start);
            c.text_fit(&v.value,Rect::new(w*0.34,r.y,w*0.63-20.0,r.h),look::BODY,look::T2,Align::Start);
        }
        let pages=self.vars.len().div_ceil(PAGE).max(1);
        button(c,f,PREV,Rect::new(20.0,350.0,80.0,28.0),"Previous",Kind::Quiet);
        button(c,f,NEXT,Rect::new(w-100.0,350.0,80.0,28.0),"Next",Kind::Quiet);
        c.text_fit(&format!("{} / {}",self.page+1,pages),Rect::new(110.0,350.0,w-220.0,28.0),look::BODY,look::T2,Align::Center);
        c.text_fit("Name",Rect::new(20.0,390.0,90.0,34.0),look::BODY,look::T2,Align::Start);
        field::field(c,f,NAME,Rect::new(110.0,390.0,w-130.0,34.0),&mut self.name,"Variable name");
        c.text_fit("Value",Rect::new(20.0,432.0,90.0,34.0),look::BODY,look::T2,Align::Start);
        field::field(c,f,VALUE,Rect::new(110.0,432.0,w-130.0,34.0),&mut self.value,"Variable value");
        button(c,f,TYPE,Rect::new(20.0,478.0,160.0,32.0),if self.expand{"Expand %variables%"}else{"Literal text"},Kind::Quiet);
        button(c,f,DELETE,Rect::new(188.0,478.0,140.0,32.0),"Review delete",Kind::Quiet);
        button(c,f,SAVE,Rect::new(w-140.0,478.0,120.0,32.0),"Review save",Kind::Accent);
        c.text_fit("Changes require review. Existing apps may need a restart.",Rect::new(20.0,h-47.0,w-140.0,30.0),Font::new(12.0,400),look::T2,Align::Start);
        button(c,f,CLOSE,Rect::new(w-112.0,h-48.0,92.0,32.0),"Close",Kind::Quiet);
    }
}
impl App for SystemProps{
    fn title(&self)->String{"System Properties".into()}
    fn min_size(&self)->(f32,f32){(600.0,570.0)}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn close(&mut self,cx:&mut Cx)->bool{if self.restoring{cx.toast("Wait for the restore-point request to finish.",None);false}else{true}}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let head=Rect::new(0.0,0.0,w,46.0);c.fill(head,0.0,look::MENU_SOLID);
        c.text_fit("System Properties",Rect::new(20.0,0.0,w-40.0,46.0),look::BODY,look::T1,Align::Start);
        if self.env{self.paint_env(c,f,w,h);return}
        c.text_fit(TABS[self.tab],Rect::new(20.0,48.0,w-40.0,28.0),Font::new(22.0,600),look::T1,Align::Start);
        c.text_fit(TAB_HELP[self.tab],Rect::new(20.0,76.0,w-40.0,21.0),look::BODY,look::T2,Align::Start);
        let tw=(w-40.0)/5.0;
        for(i,n)in NAV.iter().enumerate(){button(c,f,TAB+i as Id,Rect::new(20.0+i as f32*tw,98.0,tw-4.0,34.0),n,if self.tab==i{Kind::Accent}else{Kind::Quiet});}
        c.fill(Rect::new(16.0,144.0,w-32.0,292.0),12.0,look::CARD);
        for(i,(k,v))in self.rows.iter().enumerate(){
            let y=152.0+i as f32*39.0;let kw=(w*0.35).min(218.0);
            c.text_fit(k,Rect::new(28.0,y,kw-8.0,36.0),look::BODY,look::T2,Align::Start);
            c.text_fit(v,Rect::new(28.0+kw,y,w-56.0-kw,36.0),look::BODY,look::T1,Align::Start);
        }
        match self.tab{
            0=>{
                field::field(c,f,NAME,Rect::new(20.0,448.0,w-202.0,34.0),&mut self.rename,"Computer name");
                button(c,f,ACTION,Rect::new(w-174.0,448.0,154.0,34.0),"Rename computer",Kind::Accent);
                if !winrust_common::proc::elevated(){c.text_fit("Administrator access is required to rename this PC.",Rect::new(20.0,485.0,w-40.0,24.0),Font::new(12.0,400),look::T2,Align::Start);}
            }
            1=>{button(c,f,ACTION,Rect::new(20.0,448.0,158.0,34.0),"Device Manager",Kind::Accent);}
            2=>{button(c,f,ENV,Rect::new(20.0,448.0,206.0,34.0),"Environment variables",Kind::Accent);}
            3=>{if !self.restoring{button(c,f,ACTION,Rect::new(20.0,448.0,186.0,34.0),"Create restore point",Kind::Accent);if !winrust_common::proc::elevated(){c.text_fit("Administrator access is required.",Rect::new(218.0,448.0,w-238.0,34.0),Font::new(12.0,400),look::T2,Align::Start);}}else{c.text_fit("Requesting restore point…",Rect::new(20.0,448.0,w-40.0,34.0),look::BODY,look::T2,Align::Start);}}
            _=>{c.text_fit("Remote settings shown here are read-only.",Rect::new(20.0,448.0,w-40.0,34.0),look::BODY,look::T2,Align::Start);}
        }
        button(c,f,COPY,Rect::new(20.0,h-48.0,110.0,32.0),"Copy details",Kind::Quiet);
        button(c,f,REFRESH,Rect::new(138.0,h-48.0,92.0,32.0),"Refresh",Kind::Quiet);
        if !winrust_common::proc::elevated(){button(c,f,ADMIN,Rect::new(238.0,h-48.0,138.0,32.0),"Run as admin",Kind::Quiet);}
        button(c,f,CLOSE,Rect::new(w-112.0,h-48.0,92.0,32.0),"Close",Kind::Quiet);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left||self.env_review.is_some(){return}
        match id{
            CLOSE=>cx.close_window(),
            COPY=>cx.set_clipboard_text(self.rows.iter().map(|(k,v)|format!("{k}: {v}")).collect::<Vec<_>>().join("\r\n")),
            REFRESH=>self.refresh(),
            ADMIN=>{if start_admin(if self.env {"environment"} else {KEYS[self.tab]}){cx.close_window()}else{cx.toast("Administrator launch was cancelled or failed.",None)}}
            BACK=>{self.env=false;self.refresh();}
            ENV=>self.switch_env(false),
            USER=>self.switch_env(false),SYSTEM=>self.switch_env(true),
            PREV=>self.page=self.page.saturating_sub(1),
            NEXT=>self.page=(self.page+1).min(self.vars.len().div_ceil(PAGE).max(1)-1),
            TYPE if self.env=>{self.expand=!self.expand;}
            SAVE if self.env=>self.review_env(false,cx),
            DELETE if self.env=>self.review_env(true,cx),
            i if self.env&&i>=FIRST&&i<FIRST+PAGE as Id=>{if let Some(v)=self.vars.get(self.page*PAGE+(i-FIRST)as usize){self.name.set_text(&v.name);self.value.set_text(&v.value);self.expand=v.expand;}}
            i if i==NAME+1=>{if self.env{self.name.set_text("")}else{self.rename.set_text("")}}
            i if i==VALUE+1=>{self.value.set_text("");}
            i if i>=TAB&&i<TAB+5=>{self.tab=(i-TAB)as usize;self.env=false;self.refresh();}
            ACTION if self.tab==0=>{
                if !winrust_common::proc::elevated(){cx.toast("Run as administrator to rename the computer.",None)}
                else{match crate::sysx::rename_pc(self.rename.text.trim()){Ok(())=>{self.refresh();cx.toast("Name saved. Restart Windows to apply.",None)},Err(e)=>cx.toast(e,None)}}
            }
            ACTION if self.tab==1=>{if !start_plugin("rs-devices",&[]){cx.toast("WinRust Device Manager is not installed or could not start.",None)}}
            ACTION if self.tab==3&&!self.restoring=>{
                if !winrust_common::proc::elevated(){cx.toast("Run as administrator to request a restore point.",None)}
                else{
                    self.restoring=true;let h=cx.hwnd();
                    std::thread::spawn(move||{let p=Box::into_raw(Box::new(create_restore()));let ok=unsafe{windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(h as *mut _,RESTORE_DONE,p as usize,0)};if ok==0{drop(unsafe{Box::from_raw(p)});}});
                }
            }
            _=>{}
        }cx.invalidate();
    }
    fn command(&mut self,tag:u32,choice:usize,cx:&mut Cx){
        if tag!=ENV_REVIEW{return}
        let Some(review)=confirmed_review(self.env_review.take(),choice,self.env,self.system) else {cx.invalidate();return};
        match edit_var(&review){
            Ok(())=>{
                if review.change==VarChange::Delete{self.name.set_text("");self.value.set_text("");}
                self.refresh();
                cx.toast("Environment updated. Existing apps may require restart or sign-in.",None);
            }
            Err(e)=>{self.refresh();cx.toast(e,None);}
        }
        cx.invalidate();
    }
    fn down(&mut self,id:Id,b:Button,x:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left||self.env_review.is_some(){return}
        let field=match id{NAME if self.env=>Some(&mut self.name),NAME if self.tab==0=>Some(&mut self.rename),VALUE if self.env=>Some(&mut self.value),_=>None};
        if let Some(t)=field{t.mouse_down(x,cx.mods.shift,now_ms());cx.invalidate();}
    }
    fn drag(&mut self,id:Id,x:f32,_:f32,cx:&mut Cx){
        if self.env_review.is_some(){return}
        let field=match id{NAME if self.env=>Some(&mut self.name),NAME if self.tab==0=>Some(&mut self.rename),VALUE if self.env=>Some(&mut self.value),_=>None};
        if let Some(t)=field{t.mouse_drag(x,now_ms());cx.invalidate();}
    }
    fn release(&mut self,id:Id,_:&mut Cx){
        let field=match id{NAME if self.env=>Some(&mut self.name),NAME if self.tab==0=>Some(&mut self.rename),VALUE if self.env=>Some(&mut self.value),_=>None};
        if let Some(t)=field{t.mouse_up();}
    }
    fn key(&mut self,vk:u32,mods:Mods,cx:&mut Cx)->bool{
        if self.env_review.is_some(){return true}
        if vk==0x1b{if self.env{self.env=false;cx.invalidate()}else{cx.close_window()}return true}
        let t=match cx.focus{Some(NAME) if self.env=>Some(&mut self.name),Some(NAME) if self.tab==0=>Some(&mut self.rename),Some(VALUE) if self.env=>Some(&mut self.value),_=>None};
        if let Some(t)=t{let e=field::key(t,cx,vk,mods,now_ms());if e==Ev::Enter&&self.env{cx.focus(SAVE)}cx.invalidate();e.used()}else{false}
    }
    fn text(&mut self,s:&str,cx:&mut Cx){if self.env_review.is_some(){return}let t=match cx.focus{Some(NAME) if self.env=>Some(&mut self.name),Some(NAME) if self.tab==0=>Some(&mut self.rename),Some(VALUE) if self.env=>Some(&mut self.value),_=>None};if let Some(t)=t{field::text(t,s,now_ms());cx.invalidate();}}
    fn message(&mut self,msg:u32,wp:usize,_:isize,cx:&mut Cx){if msg==RESTORE_DONE{self.restoring=false;let r=unsafe{*Box::from_raw(wp as *mut Result<String,String>)};cx.toast(match r{Ok(s)|Err(s)=>s},None);cx.invalidate();}}
}
pub fn run(key:&str){let code=run_window(Box::new(SystemProps::new(key)),Options{class:"WinRustSystemProperties",size:(720.0,590.0),icon:1,place_file:None});quit(code as u32);}
#[cfg(test)]mod tests{use super::*;#[test]fn env_names_validated(){assert!(valid_var("JAVA_HOME"));assert!(!valid_var(""));assert!(!valid_var("A=B"));assert!(!valid_var("a\\b"));}}

#[cfg(test)]
#[test]
fn restore_restriction_labels_do_not_claim_protection_enabled(){
    assert_eq!(restriction(Some(1)),"Blocked by policy");
    assert_eq!(restriction(Some(0)),"Not blocked by this policy");
    assert_eq!(restriction(None),"No policy value");
    assert_eq!(restriction(Some(2)),"Unknown policy value (2)");
}

#[cfg(test)]
mod environment_review_tests {
    use super::*;

    fn stored(value:&str,ty:u32)->StoredVar{
        StoredVar{ty,bytes:value.encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes).collect()}
    }

    #[test]
    fn review_refuses_unsupported_or_malformed_existing_data(){
        assert_eq!(stored("%PATH%",2).decode().unwrap(),"%PATH%");
        assert_eq!(stored("",1).decode().unwrap(),"");
        assert!(stored("x",4).decode().is_err());
        assert!(stored("x\\0y",1).decode().is_ok());
        assert!(StoredVar{ty:1,bytes:vec![65,0]}.decode().is_err());
        assert!(StoredVar{ty:1,bytes:vec![65,0,0,0,66,0,0,0]}.decode().is_err());
        assert!(StoredVar{ty:1,bytes:vec![0,0xd8,0,0]}.decode().is_err());
        assert!(StoredVar{ty:1,bytes:vec![0;MAX_ENV_BYTES+2]}.decode().is_err());
    }

    #[test]
    fn review_freezes_scope_existing_bytes_type_and_proposed_action(){
        let old=stored("old",1);
        let review=EnvReview{system:false,name:"WR_TEST".into(),before:Some(old.clone()),change:VarChange::Set{value:"new".into(),expand:true}};
        assert!(review.still_current(false,&Some(old.clone())));
        assert!(!review.still_current(true,&Some(old)));
        assert!(!review.still_current(false,&Some(stored("old",2))));
        assert!(!review.still_current(false,&Some(stored("changed",1))));
        assert!(!review.still_current(false,&None));
        assert!(confirmed_review(Some(review.clone()),0,true,false).is_none());
        assert!(confirmed_review(Some(review.clone()),1,true,true).is_none());
        assert!(confirmed_review(Some(review.clone()),1,false,false).is_none());
        assert_eq!(confirmed_review(Some(review.clone()),1,true,false),Some(review.clone()));
        let dialog=review.dialog().unwrap();
        assert!(dialog.danger);
        assert_eq!(dialog.cancel,0);
        assert!(dialog.text.contains("WR_TEST")&&dialog.text.contains("Literal text: old")&&dialog.text.contains("Expand references: new"));
        let create=EnvReview{before:None,..review};
        assert!(create.still_current(false,&None));
        assert!(!create.still_current(false,&Some(stored("late arrival",1))));
    }

    #[test]
    fn field_enter_and_right_click_never_request_a_registry_change(){
        let mut p=SystemProps::unloaded(2);
        p.env=true;
        p.name.set_text("WR_TEST");
        p.value.set_text("value");
        let mut cx=Cx{focus:Some(VALUE),..Cx::default()};
        assert!(p.key(0x0d,Mods::default(),&mut cx));
        assert!(cx.reqs.iter().any(|req|matches!(req,winrust_ui::frame::Req::Focus(id) if *id==SAVE)));
        assert!(p.env_review.is_none());
        p.click(SAVE,Button::Right,0.0,0.0,&mut cx);
        p.click(DELETE,Button::Right,0.0,0.0,&mut cx);
        assert!(p.env_review.is_none());
        assert!(!cx.reqs.iter().any(|req|matches!(req,winrust_ui::frame::Req::Dialog{..})));
    }

    #[test]
    fn review_preview_is_bounded_and_names_are_not_silently_trimmed(){
        let long="\u{200b}".repeat(500);
        let preview=value_preview(&long,true);
        assert!(preview.contains("shortened")&&preview.len()<128);
        let review=EnvReview{system:true,name:" WR_TEST ".into(),before:Some(stored("old",1)),change:VarChange::Delete};
        let dialog=review.dialog().unwrap();
        assert!(dialog.text.contains("All users")&&dialog.text.contains("\" WR_TEST \"")&&dialog.text.contains("remove variable"));
        assert!(valid_var(" WR_TEST "));
        assert!(!valid_var("WR\nTEST"));
    }
}
