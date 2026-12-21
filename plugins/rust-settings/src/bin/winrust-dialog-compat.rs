//! Console harness for opt-in testing. Selects paths without writing files.
#[path="../dialog_compat.rs"]
mod dialog_compat;
use windows::{core::{Result,w},Win32::{System::Com::{CoInitializeEx,CoUninitialize,COINIT_APARTMENTTHREADED},
    UI::Shell::{*,Common::COMDLG_FILTERSPEC}}};
use dialog_compat::*;
fn run()->Result<()>{
    let args:Vec<_>=std::env::args().skip(1).collect();
    if args.first().is_some_and(|s|s=="--broker-v1"){return dialog_compat::broker(false)}
    let native=!args.iter().any(|s|s=="--system");
    let folder=args.iter().any(|s|s=="--folder");
    let open=folder||args.iter().any(|s|s=="--open");
    let multi=args.iter().any(|s|s=="--multi")&&!folder;
    if args.iter().any(|s|s=="--help"){
        println!("winrust-dialog-compat [--save | --open [--multi] | --folder] [--system]");
        println!("Explicit COM compatibility client. Returns paths only; it never saves or opens files.");
        return Ok(())
    }
    let filters=[COMDLG_FILTERSPEC{pszName:w!("Images"),pszSpec:w!("*.png;*.jpg;*.jpeg;*.webp")},
        COMDLG_FILTERSPEC{pszName:w!("Text documents"),pszSpec:w!("*.txt")},
        COMDLG_FILTERSPEC{pszName:w!("All files"),pszSpec:w!("*.*")}];
    let directory=std::env::current_dir().ok().and_then(|p|file_item(&p).ok());
    if open{
        let d=configure_open(native,|d|unsafe{
            let mut options=FOS_FORCEFILESYSTEM|FOS_PATHMUSTEXIST|FOS_DONTADDTORECENT|FOS_NOCHANGEDIR;
            if folder{options|=FOS_PICKFOLDERS}else{options|=FOS_FILEMUSTEXIST}
            if multi{options|=FOS_ALLOWMULTISELECT}
            d.SetOptions(options)?;
            d.SetTitle(if folder{w!("WinRust — Select folder")}else{w!("WinRust — Open files")})?;
            if !folder{d.SetFileTypes(&filters)?;d.SetFileTypeIndex(3)?;}
            if let Some(dir)=&directory{d.SetDefaultFolder(dir)?;}
            Ok(())
        })?;
        if let Err(e)=unsafe{d.Show(None)}{if cancelled(&e){println!("Cancelled");return Ok(())}return Err(e)}
        let array=unsafe{d.GetResults()?};
        for i in 0..unsafe{array.GetCount()?}{
            println!("Selected: {}",item_path(&unsafe{array.GetItemAt(i)?})?.display());
        }
    }else{
        let d=configure_save(native,|d|unsafe{
            d.SetOptions(FOS_FORCEFILESYSTEM|FOS_OVERWRITEPROMPT|FOS_PATHMUSTEXIST|FOS_NOREADONLYRETURN|FOS_NOCHANGEDIR|FOS_DONTADDTORECENT)?;
            d.SetTitle(w!("WinRust — Save as"))?;d.SetFileTypes(&filters)?;d.SetFileTypeIndex(2)?;
            d.SetFileName(w!("proposed-report"))?;d.SetDefaultExtension(w!("txt"))?;
            if let Some(dir)=&directory{d.SetDefaultFolder(dir)?;}Ok(())
        })?;
        if let Err(e)=unsafe{d.Show(None)}{if cancelled(&e){println!("Cancelled");return Ok(())}return Err(e)}
        println!("Selected (not written): {}",item_path(&unsafe{d.GetResult()?})?.display());
        println!("File type index: {}",unsafe{d.GetFileTypeIndex()?});
    }
    Ok(())
}
fn main(){
    // Protocol tests only parse stdin and never access the filesystem or initialize a window.
    if std::env::args().nth(1).as_deref()==Some("--check-request-v1"){
        std::process::exit(if dialog_compat::broker(true).is_ok(){0}else{2});
    }
    // This is an isolated broker, never a registered global COM server.
    // Do not operate at an elevated token in the test harness.
    if winrust_common::proc::elevated(){eprintln!("Run as a normal user.");std::process::exit(1)}
    let init=unsafe{CoInitializeEx(None,COINIT_APARTMENTTHREADED).ok()};
    let result=match init{Ok(())=>{let r=run();unsafe{CoUninitialize()};r},Err(e)=>Err(e)};
    let code=match result{Ok(())=>0,Err(e)=>{eprintln!("Dialog compatibility: {e}");1}};
    // Same renderer teardown contract as the other standalone WinRust apps.
    winrust_ui::window::quit(code);
}
