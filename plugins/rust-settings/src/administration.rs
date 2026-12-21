//! Local, read-only administration views. The query never includes user text.
//! Configuration changes stay in the corresponding Windows management console.
use std::{io::Read,os::windows::process::CommandExt,path::PathBuf,process::{Command,Stdio},
    sync::mpsc::{self,Receiver},time::{Duration,Instant}};
use winrust_ui::{core::App, frame::{Button,Cx,Frame,Id,Mods}, gfx::{Align,Canvas,Font,Rect},
    widgets::{caption,look,button::{button,Kind}},window::{Options,post,quit,run as run_window}};

struct Tool {
    title:&'static str, columns:&'static str, query:&'static str,
    program:&'static str, args:&'static [&'static str],
}
const TOOLS:[Tool;7]=[
    Tool{title:"Services",columns:"Service | State | Startup",program:"mmc.exe",args:&["services.msc"],
        query:r#"Get-CimInstance Win32_Service | Sort-Object DisplayName | ForEach-Object { row $_.DisplayName $_.State $_.StartMode }"#},
    Tool{title:"Tasks",columns:"Scheduled task | State | Folder",program:"mmc.exe",args:&["taskschd.msc"],
        query:r#"Get-ScheduledTask | Sort-Object TaskName | ForEach-Object { row $_.TaskName $_.State $_.TaskPath }"#},
    Tool{title:"Resources",columns:"Process | PID | Working set (MiB)",program:"resmon.exe",args:&[],
        query:r#"Get-Process | Sort-Object WorkingSet64 -Descending | ForEach-Object { row $_.ProcessName $_.Id ([math]::Round($_.WorkingSet64 / 1MB,1)) }"#},
    Tool{title:"Performance",columns:"Counter | Value | Unit",program:"perfmon.exe",args:&[],
        query:r#"Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor | ForEach-Object { row ('CPU '+$_.Name) $_.PercentProcessorTime '%' }; Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory | ForEach-Object { row 'Available memory' $_.AvailableMBytes 'MiB' }; Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk | ForEach-Object { row ('Disk '+$_.Name) $_.DiskBytesPersec 'bytes/s' }"#},
    Tool{title:"Computer",columns:"Device or volume | Category | Details",program:"mmc.exe",args:&["compmgmt.msc"],
        query:r#"Get-CimInstance Win32_ComputerSystem | ForEach-Object { row $_.Model 'Computer' $_.Manufacturer }; Get-CimInstance Win32_OperatingSystem | ForEach-Object { row $_.Caption 'OS build' $_.BuildNumber }; Get-CimInstance Win32_LogicalDisk | Where-Object DriveType -eq 3 | ForEach-Object { row $_.DeviceID $_.FileSystem (([math]::Round($_.FreeSpace / 1GB,1)).ToString()+' GiB free') }"#},
    Tool{title:"Firewall",columns:"Profile or rule | Enabled | Defaults or action",program:"mmc.exe",args:&["wf.msc"],
        query:r#"Get-NetFirewallProfile -PolicyStore ActiveStore | ForEach-Object { row $_.Name $_.Enabled ('In: '+$_.DefaultInboundAction+' / Out: '+$_.DefaultOutboundAction) }; Get-NetFirewallRule -PolicyStore ActiveStore | Sort-Object DisplayName | ForEach-Object { row $_.DisplayName $_.Enabled ($_.Direction.ToString()+' / '+$_.Action) }"#},
    Tool{title:"Credentials",columns:"Manager | Owner | Access",program:"control.exe",args:&["/name","Microsoft.CredentialManager"],query:""},
];
const READY:u32=0x8041;
const PAGE:usize=10;
type Entry=[String;3];
type Snapshot=Result<Vec<Entry>,String>;

fn system()->PathBuf{
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(||r"C:\Windows".into())).join("System32")
}
fn parse(data:&[u8])->Snapshot{
    let text=std::str::from_utf8(data).map_err(|_|"Unexpected response encoding.")?;
    let mut entries=Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines(){
        let mut parts=line.split('\t');
        let (Some(a),Some(b),Some(c),None)=(parts.next(),parts.next(),parts.next(),parts.next()) else{continue};
        entries.push([a,b,c].map(|s|s.chars().filter(|c|!c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')).take(300).collect()));
        if entries.len()>=4096 {break}
    }
    if entries.is_empty() && !text.trim().is_empty(){return Err("Unrecognized response from Windows.".into())}
    Ok(entries)
}
fn read(tab:usize)->Snapshot{
    let tool=&TOOLS[tab];
    if tool.query.is_empty(){
        return Ok(vec![["Credential Manager".into(),"Windows".into(),"Open in Windows".into()]])
    }
    let script=r#"$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); function row($a,$b,$c){[Console]::WriteLine((@($a,$b,$c) | ForEach-Object {([string]$_) -replace '[\x00-\x1f]',' '}) -join [char]9)}; "#;
    let root=system();
    let mut child=Command::new(root.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(&root).env("PSModulePath",root.join(r"WindowsPowerShell\v1.0\Modules"))
        .args(["-NoLogo","-NoProfile","-NonInteractive","-Command"])
        .arg(format!("{script}{}",tool.query)).creation_flags(0x08000000)
        .stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped())
        .spawn().map_err(|_|"Windows PowerShell is unavailable.")?;
    let stdout=child.stdout.take().ok_or("No response pipe.")?;
    let output=std::thread::spawn(move||{
        let mut buf=Vec::new();
        stdout.take(4*1024*1024+1).read_to_end(&mut buf).map(|_|buf)
    });
    let start=Instant::now();
    loop{
        match child.try_wait(){
            Ok(Some(status)) if status.success()=>break,
            Ok(Some(_))=>return Err("Windows refused the query or this provider is unavailable.".into()),
            Ok(None) if start.elapsed()<Duration::from_secs(25)=>std::thread::sleep(Duration::from_millis(80)),
            _=>{let _=child.kill();let _=child.wait();return Err("Query timed out. Try Refresh.".into())}
        }
    }
    let buf=output.join().map_err(|_|"Reader stopped.")?.map_err(|_|"Could not read response.")?;
    if buf.len()>4*1024*1024{return Err("Response exceeded 4 MiB.".into())}
    parse(&buf)
}
fn open_console(tab:usize)->bool{
    let t=&TOOLS[tab];
    let args:Vec<String>=t.args.iter().map(|s|if s.ends_with(".msc"){system().join(s).to_string_lossy().into_owned()}else{(*s).into()}).collect();
    winrust_common::proc::spawn_as_user(&system().join(t.program),&args).is_ok()
}

#[derive(Default)]
struct Admin{
    tab:usize,page:usize,data:Vec<Entry>,query:String,status:String,rx:Option<Receiver<Snapshot>>
}
impl Admin{
    fn refresh(&mut self,hwnd:isize){
        if self.rx.is_some(){return}
        self.data.clear();self.page=0;self.status="Reading local data…".into();
        let tab=self.tab;
        let (tx,rx)=mpsc::channel();
        match std::thread::Builder::new().name("admin-query".into()).spawn(move||{
            let result=std::panic::catch_unwind(||read(tab)).unwrap_or_else(|_|Err("Query stopped.".into()));
            let _=tx.send(result);
            post(hwnd,READY,0,0);
        }){
            Ok(_)=>self.rx=Some(rx),
            Err(_)=>self.status="Unable to start query.".into()
        }
    }
    fn rows(&self)->Vec<&Entry>{
        let q=self.query.to_lowercase();
        self.data.iter().filter(|e|q.is_empty()||e.iter().any(|v|v.to_lowercase().contains(&q))).collect()
    }
    fn advance(&mut self,next:bool){
        let last=self.rows().len().saturating_sub(1)/PAGE;
        self.page=if next{(self.page+1).min(last)}else{self.page.saturating_sub(1)};
    }
}
impl App for Admin{
    fn title(&self)->String{"WinRust Administration".into()}
    fn caption_height(&self)->f32{38.0}
    fn min_size(&self)->(f32,f32){(900.0,640.0)}
    fn start(&mut self,h:isize){self.refresh(h)}
    fn message(&mut self,msg:u32,_:usize,_:isize,cx:&mut Cx){
        if msg!=READY{return}
        let Some(rx)=self.rx.take() else{return};
        match rx.try_recv(){
            Ok(Ok(rows))=>{
                self.status=if self.tab==6{"Windows manages credentials. WinRust does not read passwords."}
                    else if rows.len()==4096{"First 4,096 entries. Use Windows for the complete list."}
                    else{"Local snapshot. Refresh to update. Use Windows to make changes."}.into();
                self.data=rows;
            }
            Ok(Err(e))=>self.status=e,
            Err(mpsc::TryRecvError::Empty)=>self.rx=Some(rx),
            Err(_)=>self.status="Worker unavailable.".into(),
        }
        cx.invalidate();
    }
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let (w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        let cap=Rect::new(0.0,0.0,w,38.0);
        c.fill(cap,0.0,look::MENU_SOLID);
        let right=caption::window_buttons(c,f,cap);
        c.text_fit("WinRust Administration",Rect::new(16.0,0.0,right-30.0,38.0),look::BODY,look::T1,Align::Start);
        let tw=(w-40.0)/TOOLS.len() as f32;
        for (i,t) in TOOLS.iter().enumerate(){
            button(c,f,20+i as Id,Rect::new(20.0+i as f32*tw,52.0,tw-4.0,34.0),t.title,if i==self.tab{Kind::Accent}else{Kind::Quiet});
        }
        let rows=self.rows();
        let filter=if self.query.is_empty(){"Type to filter".into()}else{format!("Filter: {}",self.query)};
        c.text_fit(&format!("{}   ·   {}",TOOLS[self.tab].title,rows.len()),Rect::new(22.0,95.0,w*0.4,36.0),Font::new(21.0,600),look::T1,Align::Start);
        c.text_fit(&filter,Rect::new(w*0.42,95.0,w*0.58-116.0,36.0),look::BODY,look::T2,Align::Start);
        if !self.query.is_empty(){button(c,f,8,Rect::new(w-100.0,96.0,78.0,32.0),"Clear",Kind::Quiet);}
        let rh=(h-243.0)/11.0;
        c.fill(Rect::new(20.0,142.0,w-40.0,rh*11.0),9.0,look::CARD);
        let widths=[0.47,0.20,0.33];
        let header:Vec<_>=TOOLS[self.tab].columns.split(" | ").collect();
        for i in 0..=PAGE{
            let y=142.0+i as f32*rh;
            let mut x=30.0;
            let row=if i==0{None}else{rows.get(self.page*PAGE+i-1)};
            if i!=0 && row.is_none(){break}
            if let Some(e)=row{f.item(200+i as Id,Rect::new(20.0,y,w-40.0,rh));f.tip(e.join(" · "));}
            for j in 0..3{
                let width=(w-40.0)*widths[j];
                c.text_fit(row.map_or(header[j],|e|e[j].as_str()),Rect::new(x,y,width-18.0,rh),look::BODY,if i==0{look::T2}else{look::T1},Align::Start);
                x+=width;
            }
        }
        c.text_fit(&self.status,Rect::new(22.0,h-95.0,w-44.0,32.0),look::BODY,look::T2,Align::Start);
        if self.rx.is_none(){button(c,f,1,Rect::new(20.0,h-52.0,100.0,32.0),"Refresh",Kind::Quiet);}
        if !rows.is_empty(){button(c,f,2,Rect::new(128.0,h-52.0,126.0,32.0),"Copy filtered",Kind::Quiet);}
        if self.page>0{button(c,f,3,Rect::new(270.0,h-52.0,92.0,32.0),"Previous",Kind::Quiet);}
        c.text_fit(&format!("{} / {}",self.page+1,rows.len().div_ceil(PAGE).max(1)),Rect::new(370.0,h-52.0,90.0,32.0),look::BODY,look::T2,Align::Center);
        if (self.page+1)*PAGE<rows.len(){button(c,f,4,Rect::new(465.0,h-52.0,76.0,32.0),"Next",Kind::Quiet);}
        button(c,f,5,Rect::new(w-208.0,h-52.0,188.0,32.0),"Open in Windows",Kind::Accent);
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left{return}
        match id{
            20..=26 if self.rx.is_none()=>{self.tab=(id-20) as usize;self.query.clear();self.refresh(cx.hwnd());}
            20..=26=>cx.toast("Wait for the current query to finish.",None),
            1=>self.refresh(cx.hwnd()),
            2=>{cx.set_clipboard_text(self.rows().iter().map(|e|e.join("\t")).collect::<Vec<_>>().join("\r\n"));cx.toast("Copied filtered rows.",None);}
            3=>self.advance(false),4=>self.advance(true),
            5=>if !open_console(self.tab){cx.toast("Windows could not open this console.",None);},
            8=>{self.query.clear();self.page=0;}
            _=>{}
        }
        cx.invalidate();
    }
    fn text(&mut self,v:&str,cx:&mut Cx){
        self.query.extend(v.chars().filter(|c|!c.is_control()).take(100usize.saturating_sub(self.query.chars().count())));
        self.page=0;cx.invalidate();
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{
        match vk{
            8=>{self.query.pop();self.page=0;}
            27 if !self.query.is_empty()=>{self.query.clear();self.page=0;}
            27=>cx.close_window(),33=>self.advance(false),34=>self.advance(true),
            116=>self.refresh(cx.hwnd()),_=>return false
        }
        cx.invalidate();true
    }
    fn wheel(&mut self,_:Option<Id>,_:f32,dy:f32,_:Mods,cx:&mut Cx){self.advance(dy<0.0);cx.invalidate();}
}
pub fn run(){
    let code=run_window(Box::new(Admin::default()),Options{class:"WinRustAdministration",size:(1030.0,700.0),icon:1,place_file:None});
    quit(code as u32)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn windows_provider_returns_process_rows() {
        if std::env::var_os("GITHUB_ACTIONS").is_none(){return}
        let rows=read(2).expect("read-only process snapshot");
        assert!(rows.iter().any(|row| row[1]==std::process::id().to_string()));
    }

    #[test]fn query_data_stays_local(){
        let mut a=Admin{data:parse("One\trunning\tauto\r\nTwo\tstopped\tmanual\r\n".as_bytes()).unwrap(),..Default::default()};
        a.query="STOP".into();
        assert_eq!(a.rows()[0][0],"Two");
        assert!(read(6).is_ok());
        assert!(TOOLS[6].query.is_empty());
        assert!(parse(b"bad").is_err());
        for t in TOOLS{assert_eq!(t.columns.split(" | ").count(),3);}
    }
}
