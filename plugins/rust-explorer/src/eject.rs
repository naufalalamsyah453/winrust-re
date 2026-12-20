//! Conservative safe removal of a selected removable disk. Only an exact
//! disk interface is allowed; never walk up to a USB controller/hub, force
//! a dismount, disable a devnode or ignore a PnP veto.
use std::{path::Path, ptr::{null,null_mut}};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::*,
    Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
    Storage::FileSystem::{CreateFileW, GetDriveTypeW, GetLogicalDrives, GetVolumeNameForVolumeMountPointW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{IO::DeviceIoControl, Ioctl::{GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER}, SystemInformation::GetWindowsDirectoryW},
};
use winrust_common::wide;

const FILE_DEVICE_DISK:u32=7;

fn letter(root:&Path)->Option<char>{
    let raw=root.to_str()?.as_bytes();
    if raw.len()!=3 || !raw[0].is_ascii_alphabetic() || raw[1]!=b':' || raw[2]!=b'\\' {return None}
    Some(raw[0].to_ascii_uppercase() as char)
}

fn volume_guid(letter:char)->Option<Vec<u16>>{
    let mut out=[0u16;128];
    let root=wide(&format!("{letter}:\\"));
    let ok=unsafe{GetVolumeNameForVolumeMountPointW(root.as_ptr(),out.as_mut_ptr(),out.len() as u32)};
    if ok==0{return None}
    let n=out.iter().position(|&v|v==0)?;
    (n>0).then(||out[..n].to_vec())
}

fn number(path:&[u16])->Option<u32>{
    if !path.contains(&0){return None}
    let mut num=STORAGE_DEVICE_NUMBER::default();
    let mut got=0u32;
    unsafe{
        let h=CreateFileW(path.as_ptr(),0,FILE_SHARE_READ|FILE_SHARE_WRITE,null(),OPEN_EXISTING,0,null_mut());
        if h==INVALID_HANDLE_VALUE{return None}
        let ok=DeviceIoControl(h,IOCTL_STORAGE_GET_DEVICE_NUMBER,null(),0,(&raw mut num).cast(),size_of::<STORAGE_DEVICE_NUMBER>() as u32,&mut got,null_mut());
        CloseHandle(h);
        (ok!=0 && got>=size_of::<STORAGE_DEVICE_NUMBER>() as u32 && num.DeviceType==FILE_DEVICE_DISK && num.DeviceNumber!=u32::MAX).then_some(num.DeviceNumber)
    }
}

fn volume_number(letter:char)->Option<u32>{number(&wide(&format!(r"\\.\{letter}:")))}

/// Observed when the drive-list item was populated, not after the click is
/// deferred to a worker. The drive letter alone is not consent to eject
/// whichever device happens to occupy it later.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct RemovalStamp { letter:char, guid:Vec<u16>, disk:u32 }

impl RemovalStamp {
    pub(crate) fn demo(letter:char)->Self {
        Self{letter,guid:"demo-volume".encode_utf16().collect(),disk:7}
    }
}

pub(crate) fn capture(root:&Path)->Option<RemovalStamp>{
    let letter=letter(root)?;
    let rootw=wide(&format!("{letter}:\\"));
    if unsafe{GetDriveTypeW(rootw.as_ptr())}!=2{return None}
    let guid=volume_guid(letter)?;
    let disk=volume_number(letter)?;
    // Do not combine a GUID from one occupant and a disk from another.
    if unsafe{GetDriveTypeW(rootw.as_ptr())}!=2||volume_guid(letter).as_ref()!=Some(&guid)||volume_number(letter)!=Some(disk){return None}
    Some(RemovalStamp{letter,guid,disk})
}

fn inspect_other(target:&RemovalStamp,other:char,kind:u32,number:Option<u32>)->Result<(),String>{
    if other==target.letter{return Ok(())}
    match kind {
        2|3=>match number {
            Some(disk) if disk==target.disk=>Err(format!("This device also contains {other}: — use system safe removal for the whole device.")),
            Some(_)=>Ok(()),
            None=>Err(format!("Cannot identify the disk for {other}:; safe removal refused.")),
        },
        4|5|6=>Ok(()), // network, optical and RAM disk, not a local disk volume
        _=>Err(format!("Drive {other}: has an unknown type; safe removal refused.")),
    }
}

fn check_visible_topology(target:&RemovalStamp)->Result<(),String>{
    let sys=system_letter().ok_or("Windows drive could not be identified; removal refused.")?;
    let system_disk=volume_number(sys).ok_or("Windows disk could not be identified; removal refused.")?;
    if target.disk==system_disk{return Err("The selected device contains the Windows system volume.".into())}
    let mask=unsafe{GetLogicalDrives()};
    let bit=1u32<<(target.letter as u32-'A' as u32);
    if mask==0||mask&bit==0{return Err("The drive list changed; removal refused.".into())}
    for i in 0..26{
        let other=(b'A'+i as u8) as char;
        if other==target.letter||mask&(1u32<<i)==0{continue}
        let kind=unsafe{GetDriveTypeW(wide(&format!("{other}:\\")).as_ptr())};
        let disk=if matches!(kind,2|3){volume_number(other)}else{None};
        inspect_other(target,other,kind,disk)?;
    }
    // A new visible drive appeared or disappeared during the walk.
    if unsafe{GetLogicalDrives()}!=mask{return Err("The drive list changed; refresh and try again.".into())}
    Ok(())
}

fn system_letter()->Option<char>{
    let mut buf=[0u16;1024];
    let n=unsafe{GetWindowsDirectoryW(buf.as_mut_ptr(),buf.len() as u32)} as usize;
    if n<3 || n>=buf.len(){return None}
    let root=String::from_utf16(&buf[..3]).ok()?;
    letter(Path::new(&root))
}

struct Set(HDEVINFO);
impl Drop for Set{
    fn drop(&mut self){
        if self.0!=INVALID_HANDLE_VALUE as isize{unsafe{SetupDiDestroyDeviceInfoList(self.0);}}
    }
}

fn exact_disk_node(disk:u32)->Option<u32>{
    // Same SetupAPI structure layout used by rs-devices. Match only the
    // returned disk interface itself (never its parent).
    unsafe{
        let set=Set(SetupDiGetClassDevsW(&GUID_DEVINTERFACE_DISK,null(),null_mut(),DIGCF_PRESENT|DIGCF_DEVICEINTERFACE));
        if set.0==INVALID_HANDLE_VALUE as isize{return None}
        let mut found=None;
        for i in 0..{
            let mut iface=SP_DEVICE_INTERFACE_DATA{cbSize:size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,..Default::default()};
            if SetupDiEnumDeviceInterfaces(set.0,null(),&GUID_DEVINTERFACE_DISK,i,&mut iface)==0{break}
            let mut buf=vec![0u32;512];
            let detail=buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize=size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut info=SP_DEVINFO_DATA{cbSize:size_of::<SP_DEVINFO_DATA>() as u32,..Default::default()};
            if SetupDiGetDeviceInterfaceDetailW(set.0,&iface,detail,(buf.len()*4) as u32,null_mut(),&mut info)==0{continue}
            let path=std::slice::from_raw_parts(std::ptr::addr_of!((*detail).DevicePath).cast::<u16>(),buf.len()*2-2);
            if number(path)==Some(disk){
                if found.is_some_and(|old|old!=info.DevInst){return None}
                found=Some(info.DevInst);
            }
        }
        found
    }
}

fn devnode_id(node:u32)->Option<Vec<u16>>{
    let mut out=[0u16;512];
    if unsafe{CM_Get_Device_IDW(node,out.as_mut_ptr(),out.len() as u32,0)}!=CR_SUCCESS{return None}
    let n=out.iter().position(|&v|v==0)?;
    (n>0).then(||out[..n].to_vec())
}

fn veto_reason(veto:i32)->&'static str{
    match veto{
        2|3|4|5=>"Files, apps or services are still using the device.",
        9=>"The device has insufficient power to complete removal.",
        10=>"Windows reports that the device cannot be disabled.",
        12=>"Windows did not grant permission to remove the device.",
        _=>"Windows did not approve safe removal.",
    }
}

/// Called on a worker. Every unsuccessful check aborts without touching the
/// disk. PnP itself performs the orderly removal or returns a veto.
pub(crate) fn safely_remove(root:&Path,reviewed:&RemovalStamp,_slot:&crate::jobs::ExclusiveSlot)->Result<(),String>{
    let live=capture(root).ok_or("Only a mounted, identifiable removable-media drive can be removed.")?;
    if &live!=reviewed{return Err("The selected device changed. Refresh the drive list and try again.".into())}
    check_visible_topology(reviewed)?;
    let disk=reviewed.disk;
    let node=exact_disk_node(disk).ok_or("No unique disk interface matched this volume.")?;
    let id=devnode_id(node).ok_or("The removable device has disappeared.")?;
    // Repeat the visible-volume and system-disk checks as late as possible.
    // PnP validation remains authoritative for external applications/mounts.
    check_visible_topology(reviewed)?;
    if capture(root).as_ref()!=Some(reviewed)||exact_disk_node(disk)!=Some(node)||devnode_id(node).as_ref()!=Some(&id){
        return Err("The selected device changed. Refresh the drive list and try again.".into())
    }
    let mut veto=0;
    let mut veto_name=[0u16;512];
    let result=unsafe{CM_Request_Device_EjectW(node,&mut veto,veto_name.as_mut_ptr(),veto_name.len() as u32,0)};
    if result==CR_SUCCESS{return Ok(())}
    let n=veto_name.iter().position(|&v|v==0).unwrap_or(veto_name.len());
    let name=String::from_utf16_lossy(&veto_name[..n]);
    let detail=if name.is_empty(){String::new()}else{format!(" ({name})")};
    Err(format!("{}{} (Configuration Manager code 0x{result:x}). The device was not forcibly removed.",veto_reason(veto),detail))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn only_explicit_drive_roots(){
        assert_eq!(letter(Path::new(r"e:\")),Some('E'));
        for p in [r"C:",r"E:\folder",r"\\server\share\",r"\\?\E:\",r"1:\",""]{
            assert_eq!(letter(Path::new(p)),None,"{p}");
        }
    }
    #[test]
    fn a_drive_letter_alone_does_not_identify_a_removal_target(){
        let stamp=RemovalStamp::demo('E');
        assert_ne!(stamp,RemovalStamp{disk:8,..stamp.clone()});
        assert_ne!(stamp,RemovalStamp{guid:vec![42],..stamp.clone()});
        assert_ne!(stamp,RemovalStamp{letter:'F',..stamp.clone()});
    }
    #[test]
    fn unknown_and_sibling_local_disks_fail_closed(){
        let stamp=RemovalStamp::demo('E');
        assert!(inspect_other(&stamp,'F',2,Some(stamp.disk)).is_err());
        assert!(inspect_other(&stamp,'D',3,Some(stamp.disk)).is_err());
        assert!(inspect_other(&stamp,'D',3,None).is_err());
        assert!(inspect_other(&stamp,'F',2,None).is_err());
        assert!(inspect_other(&stamp,'Z',0,None).is_err());
        assert!(inspect_other(&stamp,'D',3,Some(stamp.disk+1)).is_ok());
        for kind in [4,5,6]{assert!(inspect_other(&stamp,'Z',kind,None).is_ok());}
    }
    #[test]
    fn veto_never_claims_success(){
        assert!(veto_reason(5).contains("still using"));
        assert!(veto_reason(12).contains("permission"));
        assert!(veto_reason(-1).contains("did not approve"));
    }
}
