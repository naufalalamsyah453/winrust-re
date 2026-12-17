//! Direct, verified per-user fallback or explicitly approved native sign-in policy.
//! Do not write UserChoice, fabricate its hash, disable UCPD, or launch Windows Settings.
use super::*;
use winrust_common::reg;
use std::{collections::BTreeMap, path::{Path, PathBuf}};

const KEY: &str = r"Software\Policies\Microsoft\Windows\System";
const VALUE: &str = "DefaultAssociationsConfiguration";
const MARK: &str = "<!-- WinRust managed associations -->";
pub(super) const CLEAR_POLICY: &str = "Remove WinRust sign-in policy for this type";
type Rows = BTreeMap<String, String>;

fn valid_id(s: &str) -> bool {
    if s.starts_with('.') { crate::more::clean_ext(s).as_deref() == Some(s) }
    else { matches!(s, "http" | "https" | "mailto") }
}
fn valid_prog(s: &str) -> bool {
    !s.is_empty() && s.len() <= 255 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}
fn hex(s: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for b in s.bytes() { let _ = write!(out, "{b:02x}"); }
    out
}
fn unhex(s: &str) -> Option<String> {
    if s.len() > 4096 || !s.is_ascii() || s.len() % 2 != 0 { return None; }
    let b: Option<Vec<u8>> = (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i+2],16).ok()).collect();
    String::from_utf8(b?).ok()
}
fn path() -> Option<PathBuf> { Some(winrust_exe()?.parent()?.join("default-associations.xml")) }
fn value() -> Option<String> { reg::get_text(&format!(r"HKLM\{KEY}"), VALUE) }
fn same_path(s: &str, p: &Path) -> bool { s.eq_ignore_ascii_case(&p.to_string_lossy()) }
fn row(id: &str, prog: &str, name: &str) -> String {
    format!("  <Association Identifier=\"{id}\" ProgId=\"{prog}\" ApplicationName=\"{}\" Suggested=\"true\" />", xml_escape(name))
}
fn xml(version: u64, rows: &Rows) -> String {
    let mut out = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{MARK}\n<DefaultAssociations Version=\"{version}\">\n");
    for r in rows.values() { out.push_str(r); out.push('\n'); }
    out.push_str("</DefaultAssociations>\n"); out
}
// Read only our own strict format. Never edit an administrator's arbitrary XML.
fn parse(s: &str) -> Option<(u64, Rows)> {
    let mut lines = s.lines();
    if lines.next()? != "<?xml version=\"1.0\" encoding=\"UTF-8\"?>" || lines.next()? != MARK { return None; }
    let v = lines.next()?.strip_prefix("<DefaultAssociations Version=\"")?.strip_suffix("\">")?.parse().ok()?;
    let mut rows = Rows::new();
    while let Some(line) = lines.next() {
        if line == "</DefaultAssociations>" { return lines.next().is_none().then_some((v, rows)); }
        let (id, tail) = line.strip_prefix("  <Association Identifier=\"")?.split_once("\" ProgId=\"")?;
        let (p, tail) = tail.split_once("\" ApplicationName=\"")?;
        let n = tail.strip_suffix("\" Suggested=\"true\" />")?;
        if !valid_id(id) || !valid_prog(p) || n.contains(['<','>','"']) || rows.insert(id.into(),line.into()).is_some() { return None; }
    }
    None
}
fn owned(p: &Path) -> Option<(u64, Rows)> {
    if !same_path(&value()?, p) { return None; }
    parse(&std::fs::read_to_string(p).ok()?)
}
pub(super) fn policy_contains(id: &str) -> bool {
    path().and_then(|p| owned(&p)).is_some_and(|(_, r)| r.contains_key(id))
}
fn foreign_policy() -> bool {
    let mdm = reg::get_text(r"HKLM\SOFTWARE\Microsoft\PolicyManager\current\device\ApplicationDefaults", VALUE).is_some_and(|s| !s.is_empty());
    mdm || (reg::exists(&format!(r"HKLM\{KEY}"), Some(VALUE)) && path().and_then(|p| owned(&p)).is_none())
}

// Resolve actual registered capabilities and OpenWithProgids. Never invent a ProgID or shell command.
fn selected_prog(a: &Assoc, app: &DefApp) -> Option<String> {
    let kind = if a.protocol { "URLAssociations" } else { "FileAssociations" };
    let flags = 0x800 | if a.protocol { 0 } else { 0x2000 };
    let mut candidates: Vec<(u8,String)> = vec![];
    let mut add = |p: String, name_match: bool| {
        if !valid_prog(&p) || !reg::exists(&format!(r"HKCR\{p}"),None) { return; }
        let exe = assoc_query(&p,2,flags);
        let score = if p.eq_ignore_ascii_case(&app.exe) { 4 }
            else if exe.as_ref().is_some_and(|e| e.eq_ignore_ascii_case(&app.exe)) { 3 }
            else if name_match && !app.exe.contains(['\\','/']) && exe.as_ref().is_some_and(|e| exe_name(e)==exe_name(&app.exe)) { 2 } else { 0 };
        if score>0 {
            if let Some(m)=candidates.iter_mut().find(|m| m.1.eq_ignore_ascii_case(&p)) { m.0=m.0.max(score); }
            else { candidates.push((score,p)); }
        }
    };
    for root in ["HKCU","HKLM"] {
        for (name,ty,data) in reg::values(&format!(r"{root}\Software\RegisteredApplications")) {
            let Some(cap)=reg::text(ty,&data) else { continue };
            let Some(p)=reg::get_text(&format!(r"{root}\{cap}\{kind}"),&a.name) else { continue };
            let friendly=reg::get_text(&format!(r"{root}\{cap}"),"ApplicationName");
            add(p, name.eq_ignore_ascii_case(&app.name) || friendly.is_some_and(|n| n.eq_ignore_ascii_case(&app.name)));
        }
    }
    if !a.protocol {
        for (p,_,_) in reg::values(&format!(r"HKCR\{}\OpenWithProgids",a.name)) { add(p,false); }
        if let Some(p)=reg::get_text(&format!(r"HKCR\{}",a.name),"") { add(p,false); }
    }
    // GetName sometimes returns a ProgID itself.
    add(app.exe.clone(),false);
    candidates.sort_by(|a,b| b.0.cmp(&a.0));
    let (score,p)=candidates.first()?;
    (candidates.iter().filter(|(s,_)| s==score).count()==1).then(||p.clone())
}
fn current_prog(a: &Assoc) -> Option<String> {
    use windows_sys::Win32::UI::Shell::ASSOCSTR_PROGID;
    assoc_string(a, ASSOCSTR_PROGID)
}
fn notify() {
    use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()); }
}
fn direct(a: &Assoc, p: &str) -> bool {
    let matches=|| current_prog(a).is_some_and(|s|s.eq_ignore_ascii_case(p));
    if matches() { return true; }
    if a.protocol || value().is_some() || foreign_policy() { return false; }
    let choice=format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\{}\UserChoice",a.name);
    if reg::exists(&choice,None) { return false; }
    let sub=format!(r"Software\Classes\{}",a.name);
    let key=format!(r"HKCU\{sub}");
    let old=reg::get_text(&key,"");
    if old.is_none() && reg::exists(&key,Some("")) { return false; }
    if !set_string(HKEY_CURRENT_USER,&sub,"",p) { return false; }
    notify();
    if matches() { return true; }
    // Restore the fallback on failure, leaving protected UserChoice untouched.
    if let Some(old)=old { set_string(HKEY_CURRENT_USER,&sub,"",&old); } else { reg::delete_value(&key,""); }
    notify(); false
}
fn confirm(owner: isize, message: &str) -> bool {
    unsafe { MessageBoxW(owner as HWND,wide(message).as_ptr(),wide("WinRust Default apps").as_ptr(),MB_YESNO|MB_ICONWARNING|MB_DEFBUTTON2)==IDYES }
}

// Only this installed helper writes machine policy, after explicit approval. No arbitrary paths.
// A machine policy can only select a machine-registered ProgID.
pub fn association_policy_cli(args: &[String]) -> bool {
    if !winrust_common::proc::elevated() || foreign_policy() { return false; }
    let Some(p)=path() else { return false };
    let lock = p.with_extension("lock");
    let Ok(guard) = std::fs::OpenOptions::new().write(true).create_new(true).open(&lock) else { return false; };
    struct Unlock(PathBuf, Option<std::fs::File>);
    impl Drop for Unlock {
        fn drop(&mut self) { drop(self.1.take()); let _ = std::fs::remove_file(&self.0); }
    }
    let _unlock = Unlock(lock, Some(guard));
    if foreign_policy() { return false; }
    let mut changes: Vec<(String, Option<(String,String)>)> = Vec::new();
    if let [i] = args {
        let Some(i)=unhex(i) else{return false}; if !valid_id(&i){return false}
        changes.push((i,None));
    } else {
        if args.is_empty() || args.len()>12 || args.len()%3!=0 {return false}
        for c in args.chunks_exact(3) {
            let (Some(i),Some(g),Some(n))=(unhex(&c[0]),unhex(&c[1]),unhex(&c[2])) else {return false};
            if !valid_id(&i)||!valid_prog(&g)||n.is_empty()||n.chars().any(char::is_control)||!reg::exists(&format!(r"HKLM\Software\Classes\{g}"),None) {return false}
            if changes.iter().any(|(id,_)|id==&i) {return false}
            changes.push((i,Some((g,n))));
        }
    }
    let previous=value();
    let (v,mut rows)=if let Some(ref old)=previous {
        if !same_path(old,&p){return false}
        let Some(old)=owned(&p) else{return false}; old
    } else { 
        // A dormant managed file can remain after removing a policy; do not adopt its rows.
        if p.exists() && std::fs::read_to_string(&p).ok().and_then(|s|parse(&s)).is_none(){return false}
        let v=std::fs::read_to_string(&p).ok().and_then(|s|parse(&s)).map_or(0,|x|x.0);
        (v,Rows::new())
    };
    for (id, change) in changes {
        if let Some((g,n))=change { rows.insert(id.clone(),row(&id,&g,&n)); }
        else if rows.remove(&id).is_none(){return false}
    }
    if rows.is_empty() {
        // Keep a dormant empty file with version history, so re-enabling policy does not reuse an old version.
        if !reg::delete_value(&format!(r"HKLM\{KEY}"),VALUE){return false}
    }
    let Some(v)=v.checked_add(1) else{return false};
    let tmp=p.with_extension(format!("{}.tmp",std::process::id()));
    if std::fs::write(&tmp,xml(v,&rows)).is_err(){return false}
    if std::fs::rename(&tmp,&p).is_err(){let _=std::fs::remove_file(&tmp);return false}
    if rows.is_empty(){return true}
    if !set_string(HKEY_LOCAL_MACHINE,KEY,VALUE,&p.to_string_lossy()){return false}
    value().is_some_and(|s|same_path(&s,&p))
}

pub fn assoc_pick(a: &Assoc, i: usize, owner: isize, done: Note) {
    let key=format!("{}|{}",a.name,a.protocol);
    let cached=handlers_cache().lock().ok().and_then(|c|c.get(&key).map(|h|h.1.clone()));
    let apps=cached.unwrap_or_else(||assoc_apps(a).0);
    let Some(app)=apps.get(i) else{done("App list changed; select again.".into());return};
    if !valid_id(&a.name){done("Unsupported association.".into());return}
    let clear=app.exe.is_empty()&&app.name==CLEAR_POLICY;
    let args=if clear {
        if !policy_contains(&a.name)||!confirm(owner,"Remove WinRust's device-wide sign-in policy for this type? The currently applied default is not reset."){done("No changes made.".into());return}
        format!("--assoc-policy {}",hex(&a.name))
    } else {
        let Some(p)=selected_prog(a,app) else{done(format!("{}: no unambiguous registered ProgID for {}. Nothing changed.",a.name,app.name));return};
        let mut targets = vec![(a.clone(), p.clone())];
        if a.name == "http" && a.protocol {
            let chosen = DefApp { name: app.name.clone(), exe: assoc_query(&p,2,0x800).unwrap_or_else(|| app.exe.clone()) };
            for (id, protocol) in [("https",true),(".htm",false),(".html",false)] {
                let other = Assoc { name:id.into(), protocol };
                if let Some(g) = selected_prog(&other,&chosen).or_else(||selected_prog(&other,app)) {
                    targets.push((other,g));
                } else if protocol {
                    done("The selected browser has no unambiguous HTTPS registration; no partial browser change was made.".into()); return;
                }
            }
        }
        if (targets.len()==1 && direct(a,&p)) || targets.iter().all(|(a,p)|current_prog(a).is_some_and(|s|s.eq_ignore_ascii_case(p))) {
            if let Ok(mut c)=handlers_cache().lock(){c.clear();}
            done(format!("{} is the verified default for the selected type(s).",app.name));return
        }
        if foreign_policy(){done("An existing administrator policy is active; WinRust will not replace it.".into());return}
        if targets.iter().any(|(_,p)|!reg::exists(&format!(r"HKLM\Software\Classes\{p}"),None)){
            done("A selected handler is not registered for all users. The protected default was not changed.".into());return
        }
        let scope = targets.iter().map(|(a,_)|a.name.as_str()).collect::<Vec<_>>().join(", ");
        if !confirm(owner,&format!("Set {scope} to {} using the DEVICE-WIDE sign-in policy?\n\nThis may affect other users and reapply other WinRust policy entries. Administrator approval is required. Windows 11 22H2+ supports suggested associations once per version; older builds may reapply at sign-in.\n\nWindows Settings will not open.",app.name)){done("No changes made.".into());return}
        let mut args = String::from("--assoc-policy");
        for (a,p) in targets { args.push_str(&format!(" {} {} {}",hex(&a.name),hex(&p),hex(&app.name))); }
        args
    };
    let Some(exe)=winrust_common::installed(r"rust-settings\rust-settings.exe") else{done("Installed WinRust Settings not found.".into());return};
    let label=a.name.clone();
    std::thread::spawn(move||{
        let ok=run_elevated_hidden(&exe,&args);
        if let Ok(mut c)=handlers_cache().lock(){c.clear();}
        done(if !ok{"Policy write failed, unsupported registration or administrator approval denied.".into()}
            else if clear{format!("{label}: policy removed; current default unchanged.")}
            else{format!("{label}: policy saved. Sign out and sign in; WinRust will show the actual default.")});
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn strict_xml_roundtrip(){
        let mut r=Rows::new();r.insert(".pdf".into(),row(".pdf","Reader.PDF","Reader & \"PDF\""));r.insert("https".into(),row("https","Browser.URL","Browser"));
        let x=xml(42,&r);assert!(x.contains("Reader &amp; &quot;PDF&quot;"));assert_eq!(parse(&x),Some((42,r)));
        assert!(parse(&x.replace(MARK,"<!-- External -->")).is_none());assert!(parse(&x.replace("Reader.PDF",r"bad\path")).is_none());
        assert_eq!(unhex(&hex("Café & browser")),Some("Café & browser".into()));assert_eq!(unhex("zz"),None);assert!(!valid_id("file://foo"));
    }
}
