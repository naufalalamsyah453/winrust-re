//! Reviewed daily tasks and current-user generic credentials.
use super::*;
use windows_sys::Win32::Security::Credentials::{
    CREDENTIALW, CRED_TYPE_GENERIC, CRED_PERSIST_LOCAL_MACHINE, CredReadW, CredWriteW, CredFree,
};
const FIRST: Id = 810;
const SECOND: Id = 811;
const LAST: Id = 812;
const REVIEW: Id = 813;
const SAVE: Id = 814;
const RESET: Id = 815;
const SCRIPT: &str = include_str!("schedule.ps1");

// Fixed storage avoids leaving old allocations behind on growth.
struct Secret {
    data: Box<[u16; 1280]>,
    len: usize,
}
impl Secret {
    fn clear(&mut self) {
        for n in self.data.iter_mut() { unsafe { std::ptr::write_volatile(n,0); } }
        self.len = 0;
    }
    fn pop(&mut self) {
        while self.len > 0 {
            self.len -= 1;
            let low = (0xdc00..=0xdfff).contains(&self.data[self.len]);
            unsafe { std::ptr::write_volatile(&mut self.data[self.len],0); }
            if !low { break }
        }
    }
}
impl Drop for Secret { fn drop(&mut self) { self.clear(); } }

pub(super) struct Form {
    task: bool,
    before: Option<(String,String)>,
    name: String,
    value: String,
    program: String,
    password: Secret,
    field: Id,
    review: bool,
    error: Option<&'static str>,
}

impl Form {
    pub(super) fn new(tab: Tab, detail: Option<&Detail>) -> Result<Self, &'static str> {
        let task = tab == Tab::Tasks;
        let mut f = Self { task, before: None, name:String::new(), value:String::new(), program:String::new(),
            password: Secret { data:Box::new([0;1280]),len:0 }, field:FIRST, review:false, error:None };
        if let Some(d) = detail {
            let row = |k:&str| d.rows.iter().find(|r| r[0]==k).map(|r|r[1].clone()).ok_or("Refresh the properties first.");
            if task {
                if row("State")? != "Disabled" || row("Description")? != "WinRust daily application v1" {
                    return Err("Disable a WinRust daily task first. For other tasks use Windows.")
                }
                f.name = d.key.strip_prefix(r"\WinRust-").ok_or("Only WinRust daily tasks can be edited.")?.into();
                f.value = row("Daily time")?;
                f.program = row("Action")?;
                f.before = Some((f.value.clone(), f.program.clone()));
                f.validate()?;
            } else {
                f.name = d.key.strip_prefix("1|").ok_or("Use Windows for non-generic credentials.")?.into();
                f.value = row("User")?;
                f.before = Some((f.value.clone(),row("Revision")?));
            }
            f.field = SECOND;
        }
        Ok(f)
    }

    fn validate(&self) -> Result<(), &'static str> {
        if let Some(e) = self.error { return Err(e) }
        if self.name.is_empty() || self.name.trim()!=self.name || self.name.chars().any(unsafe_char) {
            return Err("Enter a target or name without outer spaces or control characters.")
        }
        if self.task {
            if self.name.eq_ignore_ascii_case("update") { return Err("This name is reserved for WinRust updates.") }
            if self.name.len()>60 || !self.name.bytes().all(|b|b.is_ascii_alphanumeric() || b" _.-".contains(&b)) {
                return Err("Use up to 60 letters, digits, spaces, dots, underscores or hyphens.")
            }
            let v = self.value.as_bytes();
            if v.len()!=5 || v[2]!=b':' || ![v[0],v[1],v[3],v[4]].iter().all(u8::is_ascii_digit)
                || &v[..2]>b"23".as_slice() || &v[3..]>b"59".as_slice() { return Err("Enter local time in HH:mm format.") }
            if !firewall::valid_program(&self.program) { return Err("Choose a local .exe file.") }
        } else {
            if self.name.encode_utf16().count()>300 || self.value.is_empty() || self.value.encode_utf16().count()>256
                || self.value.chars().any(unsafe_char) { return Err("Check the credential target and username.") }
            if self.password.len==0 { return Err("Enter a new password. The existing password is never displayed.") }
        }
        Ok(())
    }

    pub(super) fn text(&mut self, s:&str) {
        if self.review || self.error.is_some() { return }
        if self.field==LAST {
            if self.task { return }
            if s.chars().any(char::is_control) { return }
            if self.password.len+s.encode_utf16().count()>self.password.data.len() {
                self.error=Some("Password too long. Clear the field and enter it again."); return
            }
            for unit in s.encode_utf16() {
                self.password.data[self.password.len]=unit;
                self.password.len+=1;
            }
        } else {
            if self.field==FIRST && self.before.is_some() { return }
            let target=if self.field==FIRST { &mut self.name } else { &mut self.value };
            if s.chars().any(unsafe_char) { return }
            if target.len()+s.len()>1200 { self.error=Some("Input too long. Clear the field."); return }
            target.push_str(s);
        }
    }

    pub(super) fn key(&mut self, vk:u32) -> bool {
        if vk==27 {
            if !self.review { return true }
            self.review=false;
        } else if !self.review {
            match vk {
                8 => self.erase(false),
                9 if self.error.is_none() => {
                    self.field = if self.field==FIRST {SECOND}
                        else if self.field==SECOND && !self.task {LAST}
                        else if self.before.is_some() {SECOND} else {FIRST};
                }
                _=>{}
            }
        }
        false
    }
    fn erase(&mut self, all:bool) {
        if all { self.error=None; }
        match self.field {
            FIRST if self.before.is_none()=>if all {self.name.clear()} else {self.name.pop();},
            SECOND=>if all {self.value.clear()} else {self.value.pop();},
            LAST=>if all {self.password.clear()} else {self.password.pop()},
            _=>{}
        }
    }
    pub(super) fn choose(&mut self, paths:&[std::path::PathBuf]) -> bool {
        let [path]=paths else {return false};
        let Some(p)=path.to_str() else {return false};
        if !self.task || self.review || !firewall::valid_program(p) || !path.is_file() {return false}
        self.program=p.into();
        true
    }
    pub(super) fn click(&mut self,id:Id,cx:&mut Cx,picker:&mut Option<Picker>)->bool {
        if self.review {
            if id==REVIEW { self.review=false; return false }
            return id==SAVE && self.validate().is_ok()
        }
        match id {
            RESET=>self.erase(true),
            REVIEW=>match self.validate() {
                Ok(())=>{ self.review=true; cx.focus(CANCEL); }
                Err(e)=>cx.toast(e,None),
            },
            LAST if self.task=>*picker=Some(Picker::open_filtered(None,"Choose daily application","Applications (*.exe)",&["exe"],cx).local_only()),
            FIRST if self.before.is_some()=>{},
            FIRST..=LAST if self.error.is_none()=>self.field=id,
            _=>{}
        }
        false
    }
    pub(super) fn draw(&self,c:&mut Canvas<'_>,f:&mut Frame<'_>) {
        let (w,h)=f.size;
        let (title,labels,notice)=if self.task {
            ("Daily application",["Task name","Time (HH:mm)","Application"],"Runs as the signed-in user at local time. Saved disabled. Enable separately.")
        } else {
            ("Generic credential",["Target","Username","New password"],"Saved for your Windows account on this PC. Editing replaces the password.")
        };
        let action=if self.review {"Review"} else if self.before.is_some() {"Edit"} else {"New"};
        c.text_fit(&format!("{action} · {title}"),Rect::new(24.,60.,w-48.,42.),Font::new(22.,600),look::T1,Align::Start);
        let name=if self.task {format!("WinRust-{}",self.name)} else {self.name.clone()};
        let last=if self.task {
            if self.program.is_empty() {"Choose .exe…".into()} else {self.program.clone()}
        } else if self.password.len==0 {"Enter password".into()} else {"••••••••".into()};
        for (i,value) in [name,self.value.clone(),last].into_iter().enumerate() {
            let id=FIRST+i as Id;
            let y=130.+i as f32*58.;
            c.text_fit(labels[i],Rect::new(24.,y,174.,38.),look::BODY,look::T2,Align::Start);
            let r=Rect::new(202.,y,w-230.,38.);
            if self.review || (i==0 && self.before.is_some()) {
                f.item(id,r);
                c.text_fit(&value,r,look::BODY,look::T1,Align::Start);
            } else {
                button(c,f,id,r,&value,if self.field==id {Kind::Accent} else {Kind::Quiet});
            }
            f.tip(value);
        }
        c.text_fit(notice,Rect::new(24.,300.,w-48.,38.),look::BODY,look::T1,Align::Start);
        if let Some((old,extra))=&self.before {
            let line=if self.task {format!("Previous · {old} · {extra}")} else {format!("Previous username · {old}")};
            c.text_fit(&line,Rect::new(24.,345.,w-48.,32.),look::BODY,look::T2,Align::Start);
        }
        if let Some(e)=self.error { c.text_fit(e,Rect::new(24.,h-106.,w-48.,32.),look::BODY,look::RED,Align::Start); }
        button(c,f,CANCEL,Rect::new(24.,h-55.,110.,32.),"Cancel",Kind::Quiet);
        button(c,f,REVIEW,Rect::new(150.,h-55.,140.,32.),if self.review {"Back to edit"} else {"Review"},Kind::Quiet);
        if self.review {button(c,f,SAVE,Rect::new(w-188.,h-55.,160.,32.),"Save",Kind::Accent);}
        else {button(c,f,RESET,Rect::new(306.,h-55.,140.,32.),"Clear field",Kind::Quiet);}
    }

    pub(super) fn save(mut self)->Result<Entry,String> {
        if !self.review {return Err("Review required.".into())}
        self.validate()?;
        if self.task {
            if !std::path::Path::new(&self.program).is_file() {return Err("Application no longer available.".into())}
            let mut data=format!("WinRust-{}|{}|{}",self.name,self.value,self.program);
            if let Some((old,exe))=&self.before {data.push_str(&format!("|{old}|{exe}"));}
            let mut rows=ops::parse(&ops::powershell(SCRIPT,&data)?)?;
            if rows.len()!=1 || rows[0][0]!="Saved" {return Err("Could not verify task.".into())}
            return Ok(rows.remove(0))
        }
        write_generic(&mut self,CRED_PERSIST_LOCAL_MACHINE)?;
        Ok(["Saved".into(),self.name.clone(),"Generic".into(),format!("1|{}",self.name)])
    }
}
fn unsafe_char(c:char)->bool { c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') }

fn write_generic(f:&mut Form, persist:u32)->Result<(),String> {
    let mut target=winrust_common::wide(&f.name);
    let mut user=winrust_common::wide(&f.value);
    let mut existing=std::ptr::null_mut::<CREDENTIALW>();
    let found=unsafe { CredReadW(target.as_ptr(),CRED_TYPE_GENERIC,0,&mut existing) }!=0;
    if !found && unsafe { windows_sys::Win32::Foundation::GetLastError() }!=windows_sys::Win32::Foundation::ERROR_NOT_FOUND {
        return Err("Cannot verify credential target.".into())
    }
    let mut new:CREDENTIALW=unsafe{std::mem::zeroed()};
    new.Type=CRED_TYPE_GENERIC;
    new.TargetName=target.as_mut_ptr();
    new.Persist=persist;
    let written=unsafe {
        let c=if found {
            let old=&mut *existing;
            ops::wipe_blob(old);
            if f.before.as_ref().map(|(_,rev)| rev)!=Some(&ops::revision(old)) {
                CredFree(existing.cast());
                return Err("Target exists or has changed. Refresh before editing.".into())
            }
            old
        } else {
            if f.before.is_some() {return Err("The credential was removed.".into())}
            &mut new
        };
        // Preserve attributes, comment, alias and lifetime on an update.
        let mut write=std::ptr::read(c);
        write.UserName=user.as_mut_ptr();
        write.CredentialBlobSize=(f.password.len*2) as u32;
        write.CredentialBlob=f.password.data.as_mut_ptr().cast();
        let ok=CredWriteW(&write,0)!=0;
        if found { CredFree(existing.cast()); }
        ok
    };
    f.password.clear();
    if !written {return Err("Windows refused the credential write.".into())}
    let rows=ops::detail(Tab::Credentials,&format!("1|{}",f.name))?;
    if !rows.iter().any(|r|r[0]=="User" && r[1]==f.value) {return Err("Credential write could not be verified.".into())}
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn daily_time_and_target_are_strict() {
        let mut f=Form::new(Tab::Tasks,None).unwrap();
        f.name="My app".into();
        f.program=r"C:\Program Files\Example.exe".into();
        for t in ["24:00","12:60","1:00","00:00|x","é:99"] {
            f.value=t.into(); assert!(f.validate().is_err());
        }
        f.value="23:59".into();
        assert!(f.validate().is_ok());
        f.name="a|b".into();
        assert!(f.validate().is_err());
        assert!(!SCRIPT.contains("-Force"));
    }
    #[test]
    fn password_is_not_a_label_and_is_cleared() {
        let mut f=Form::new(Tab::Credentials,None).unwrap();
        f.text("Target"); f.key(9); f.text("User"); f.key(9); f.text("🦀");
        assert_eq!(f.password.len,2);
        f.key(8);
        assert!(f.password.data.iter().all(|&u|u==0));
        f.text("x");
        assert!(f.validate().is_ok());
        assert!(f.save().is_err());
    }
    #[test]
    fn session_only_generic_create_duplicate_and_edit() {
        if std::env::var_os("GITHUB_ACTIONS").is_none(){return}
        use windows_sys::Win32::Security::Credentials::CRED_PERSIST_SESSION;
        let mut f=Form::new(Tab::Credentials,None).unwrap();
        f.name=format!("WinRust-editor-test-{}",std::process::id());
        f.value="first".into(); f.field=LAST; f.text("test-one");
        write_generic(&mut f,CRED_PERSIST_SESSION).unwrap();
        assert_eq!(f.password.len,0);
        let key=format!("1|{}",f.name);
        f.text("test-two");
        assert!(write_generic(&mut f,CRED_PERSIST_SESSION).is_err());
        let d=Detail{rows:ops::detail(Tab::Credentials,&key).unwrap(),key:key.clone(),..Detail::default()};
        let mut edit=Form::new(Tab::Credentials,Some(&d)).unwrap();
        edit.value="second".into(); edit.field=LAST; edit.text("test-two");
        write_generic(&mut edit,CRED_PERSIST_SESSION).unwrap();
        ops::apply(Tab::Credentials,Action::Delete,&key).unwrap();
    }
    #[test]
    fn daily_task_provider_checks_identity_time_and_stale_edits() {
        if std::env::var_os("GITHUB_ACTIONS").is_none(){return}
        let mock=r#"
$script:mockTime='2026-01-01T07:00:00'
function Get-ScheduledTask {
    [pscustomobject]@{TaskName='WinRust-Test'; Description='WinRust daily application v1'; State='Disabled'
        Principal=[pscustomobject]@{UserId=$me.Name; LogonType='Interactive'; RunLevel='Limited'}
        Actions=@([pscustomobject]@{CimClass=@{CimClassName='MSFT_TaskExecAction'}; Execute='C:\Example.exe'})
        Triggers=@([pscustomobject]@{CimClass=@{CimClassName='MSFT_TaskDailyTrigger'}; DaysInterval=1;Enabled=$true; StartBoundary=$script:mockTime})}
}
function New-ScheduledTaskSettingsSet([switch]$Disable){if(!$Disable){throw 'not disabled'}}
function New-ScheduledTaskAction($Execute){$Execute}
function New-ScheduledTaskTrigger($At,[switch]$Daily){$At}
function New-ScheduledTaskPrincipal($UserId,$LogonType,$RunLevel){if($RunLevel -ne 'Limited'){throw 'wrong role'}}
function Set-ScheduledTask($Trigger){$script:mockTime=$Trigger}
function Register-ScheduledTask($Trigger){$script:mockTime=$Trigger}
"#;
        let run=|v:&str|ops::powershell(&format!("{mock}{SCRIPT}"),v);
        let req=r"WinRust-Test|08:15|C:\Example.exe";
        assert!(run(req).is_ok());
        assert!(run(&format!(r"{req}|07:00|C:\Example.exe")).is_ok());
        assert!(run(&format!(r"{req}|07:01|C:\Example.exe")).is_err());
    }
}
