//! File History configuration read-only adapter. A configured backup target is
//! not proof that a backup exists, is connected, or contains the current item.
use super::{Rows,row};
use windows::Win32::{
    Storage::FileHistory::{FhConfigMgr,IFhConfigMgr,FHCFG_E_CONFIG_FILE_NOT_FOUND,
        FHCFG_E_TARGET_NOT_CONFIGURED,FHCFG_E_TARGET_NOT_CONNECTED,FH_STATUS_DISABLED,
        FH_STATUS_DISABLED_BY_GP,FH_STATUS_ENABLED,FH_STATUS_REHYDRATING,FH_TARGET_URL},
    System::Com::{CLSCTX_INPROC_SERVER,COINIT_MULTITHREADED,CoCreateInstance,CoInitializeEx,CoUninitialize},
};
pub(super) const ROW_COUNT:usize=3;
// The history rows have a fixed count in every state, so their independent
// worker cannot shift the VSS action row while a copy is being reviewed.
pub(super) fn vss_row(row:usize)->Option<usize>{row.checked_sub(ROW_COUNT)}
pub(super) enum View{
    Idle,
    Loading,
    MissingConfig,
    Unavailable(String),
    Configured{status:String,target:String},
}
impl View{
    pub(super) fn rows(&self)->Rows{
        let(status,target)=match self{
            Self::Idle=>("Not checked".into(),"Not checked".into()),
            Self::Loading=>("Checking configuration…".into(),"Checking target…".into()),
            Self::MissingConfig=>("No current user configuration".into(),"Not established".into()),
            Self::Unavailable(e)=>(format!("Unavailable: {e}"),"Not established".into()),
            Self::Configured{status,target}=>(status.clone(),target.clone()),
        };
        vec![row("File History",status),row("Backup target",target),
            row("History versions","Not enumerated")]
    }
}
struct Com;
impl Com{
    fn init()->windows::core::Result<Self>{
        unsafe{CoInitializeEx(None,COINIT_MULTITHREADED)}.ok()?;
        Ok(Self)
    }
}
impl Drop for Com{fn drop(&mut self){unsafe{CoUninitialize()}}}
fn status_text(n:i32)->String{
    match n{
        x if x==FH_STATUS_DISABLED.0=>"Disabled",
        x if x==FH_STATUS_DISABLED_BY_GP.0=>"Disabled by policy",
        x if x==FH_STATUS_ENABLED.0=>"Enabled",
        x if x==FH_STATUS_REHYDRATING.0=>"Reassociating configuration",
        _=>"Unknown configuration status",
    }.into()
}
fn safe_display(s:String)->String{
    if s.trim().is_empty(){return "Target path unavailable".into()}
    // Do not interpret the returned path, access it, or create a link.
    // Replace control characters to preserve the row/clipboard structure.
    s.chars().map(|c|if c.is_control(){'�'}else{c}).collect()
}
pub(super) fn inspect()->View{
    let _com=match Com::init(){Ok(c)=>c,Err(e)=>return View::Unavailable(format!("COM {}",e.code()))};
    // Only inspect existing configuration for the current Windows caller.
    // In particular: never CreateDefaultConfiguration or SaveConfiguration,
    // ValidateTarget, provision targets, start a service, or change policies.
    let mgr:IFhConfigMgr=match unsafe{CoCreateInstance(&FhConfigMgr,None,CLSCTX_INPROC_SERVER)}{
        Ok(m)=>m,Err(e)=>return View::Unavailable(format!("Provider {}",e.code())),
    };
    if let Err(e)=unsafe{mgr.LoadConfiguration()}{
        return if e.code()==FHCFG_E_CONFIG_FILE_NOT_FOUND{View::MissingConfig}
        else{View::Unavailable(format!("Configuration {}",e.code()))};
    }
    let status=match unsafe{mgr.GetBackupStatus()}{
        Ok(value)=>status_text(value.0),
        Err(e)=>format!("Status unavailable ({})",e.code()),
    };
    let target=match unsafe{mgr.GetDefaultTarget()}{
        Ok(t)=>match unsafe{t.GetStringProperty(FH_TARGET_URL)}{
            Ok(value)=>safe_display(value.to_string()),
            Err(e)=>format!("Path unavailable ({})",e.code()),
        },
        Err(e)if e.code()==FHCFG_E_TARGET_NOT_CONFIGURED=>"No target configured".into(),
        Err(e)if e.code()==FHCFG_E_TARGET_NOT_CONNECTED=>"Target not connected".into(),
        Err(e)=>format!("Target unavailable ({})",e.code()),
    };
    View::Configured{status,target}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn unknown_is_not_disabled_and_disabled_is_not_absence_of_backups(){
        assert_eq!(status_text(FH_STATUS_DISABLED.0),"Disabled");
        assert_eq!(status_text(FH_STATUS_DISABLED_BY_GP.0),"Disabled by policy");
        assert_eq!(status_text(FH_STATUS_ENABLED.0),"Enabled");
        assert_eq!(status_text(FH_STATUS_REHYDRATING.0),"Reassociating configuration");
        assert_eq!(status_text(900),"Unknown configuration status");
        let rows=View::Configured{status:status_text(FH_STATUS_DISABLED.0),target:"E:\\".into()}.rows();
        assert_eq!(rows[2].1,"Not enumerated");
    }
    #[test]
    fn all_states_preserve_vss_row_mapping(){
        for v in [View::Idle,View::Loading,View::MissingConfig,View::Unavailable("test".into()),
            View::Configured{status:"Enabled".into(),target:"E:\\".into()}]{
            assert_eq!(v.rows().len(),ROW_COUNT);
        }
        assert_eq!(vss_row(2),None);
        assert_eq!(vss_row(3),Some(0));
        assert_eq!(vss_row(7),Some(4));
    }
    #[test]
    fn target_display_never_invents_a_path(){
        assert_eq!(safe_display(String::new()),"Target path unavailable");
        assert_eq!(safe_display("D:\\".into()),"D:\\");
        assert_eq!(safe_display("A\nB".into()),"A�B");
    }
}
