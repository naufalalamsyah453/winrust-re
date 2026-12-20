//! Conservative safe removal of a selected removable or verified fixed USB disk. Only an exact
//! disk interface is allowed; never walk up to a USB controller/hub, force
//! a dismount, disable a devnode or ignore a PnP veto.
use std::{collections::HashSet, path::Path, ptr::{null,null_mut}};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::*,
    Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE, ERROR_NO_MORE_FILES},
    Storage::FileSystem::{CreateFileW, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetDriveTypeW, GetLogicalDrives, GetVolumeNameForVolumeMountPointW, BusTypeUsb, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
    System::{IO::DeviceIoControl, Ioctl::{GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER,
        IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY, StorageDeviceProperty, PropertyStandardQuery,
        STORAGE_DESCRIPTOR_HEADER, STORAGE_DEVICE_DESCRIPTOR, VOLUME_DISK_EXTENTS, DISK_EXTENT}, SystemInformation::GetWindowsDirectoryW},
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

struct DiskHandle(HANDLE);
impl Drop for DiskHandle{
    fn drop(&mut self){unsafe{CloseHandle(self.0);}}
}

fn open_disk(path:&[u16])->Option<DiskHandle>{
    if !path.contains(&0){return None}
    let h=unsafe{CreateFileW(path.as_ptr(),0,FILE_SHARE_READ|FILE_SHARE_WRITE,null(),OPEN_EXISTING,0,null_mut())};
    if h==INVALID_HANDLE_VALUE{return None}
    Some(DiskHandle(h))
}

fn number_handle(h:HANDLE)->Option<u32>{
    let mut num=STORAGE_DEVICE_NUMBER::default();
    let mut got=0u32;
    let ok=unsafe{DeviceIoControl(h,IOCTL_STORAGE_GET_DEVICE_NUMBER,null(),0,(&raw mut num).cast(),size_of::<STORAGE_DEVICE_NUMBER>() as u32,&mut got,null_mut())};
    (ok!=0 && got==size_of::<STORAGE_DEVICE_NUMBER>() as u32 && num.DeviceType==FILE_DEVICE_DISK && num.DeviceNumber!=u32::MAX).then_some(num.DeviceNumber)
}

fn number(path:&[u16])->Option<u32>{number_handle(open_disk(path)?.0)}

const MAX_DESCRIPTOR_BYTES:usize=64*1024;
const BUS_OFFSET:usize=std::mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR,BusType);

fn read_u32(bytes:&[u8],at:usize)->Option<u32>{
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

// Treat the variable-length descriptor as bytes: never materialize an
// untrusted C descriptor containing boolean/other non-integer fields.
fn descriptor_is_usb(bytes:&[u8])->bool{
    let Some(version)=read_u32(bytes,0).map(|v|v as usize) else{return false};
    let Some(size)=read_u32(bytes,4).map(|v|v as usize) else{return false};
    version>=BUS_OFFSET+4 && version<=size && size<=bytes.len()
        && size<=MAX_DESCRIPTOR_BYTES && read_u32(bytes,BUS_OFFSET)==Some(BusTypeUsb as u32)
}

fn physical_usb(disk:u32)->bool{
    let Some(h)=open_disk(&wide(&format!(r"\\.\PhysicalDrive{disk}"))) else{return false};
    if number_handle(h.0)!=Some(disk){return false}
    let query=STORAGE_PROPERTY_QUERY{PropertyId:StorageDeviceProperty,QueryType:PropertyStandardQuery,AdditionalParameters:[0]};
    let mut header=STORAGE_DESCRIPTOR_HEADER::default();
    let mut got=0u32;
    let ok=unsafe{DeviceIoControl(h.0,IOCTL_STORAGE_QUERY_PROPERTY,(&raw const query).cast(),size_of::<STORAGE_PROPERTY_QUERY>() as u32,(&raw mut header).cast(),size_of::<STORAGE_DESCRIPTOR_HEADER>() as u32,&mut got,null_mut())};
    let size=header.Size as usize;
    if ok==0 || got as usize!=size_of::<STORAGE_DESCRIPTOR_HEADER>() || !(BUS_OFFSET+4..=MAX_DESCRIPTOR_BYTES).contains(&size){return false}
    let mut bytes=vec![0u8;size];
    let mut got=0u32;
    let ok=unsafe{DeviceIoControl(h.0,IOCTL_STORAGE_QUERY_PROPERTY,(&raw const query).cast(),size_of::<STORAGE_PROPERTY_QUERY>() as u32,bytes.as_mut_ptr().cast(),size as u32,&mut got,null_mut())};
    ok!=0 && bytes.get(..got as usize).is_some_and(descriptor_is_usb) && number_handle(h.0)==Some(disk)
}

fn volume_number(letter:char)->Option<u32>{number(&wide(&format!(r"\\.\{letter}:")))}

/// Observed when the drive-list item was populated, not after the click is
/// deferred to a worker. The drive letter alone is not consent to eject
/// whichever device happens to occupy it later.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum RemovalClass { RemovableMedia, FixedUsb }

#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct RemovalStamp { letter:char, guid:Vec<u16>, disk:u32, class:RemovalClass }

impl RemovalStamp {
    pub(crate) fn demo(letter:char)->Self {
        Self{letter,guid:"demo-volume".encode_utf16().collect(),disk:7,class:RemovalClass::RemovableMedia}
    }

    #[cfg(test)]
    pub(crate) fn demo_fixed_usb(letter:char)->Self{
        Self{class:RemovalClass::FixedUsb,..Self::demo(letter)}
    }
}

pub(crate) fn capture(root:&Path)->Option<RemovalStamp>{
    let letter=letter(root)?;
    let rootw=wide(&format!("{letter}:\\"));
    let kind=unsafe{GetDriveTypeW(rootw.as_ptr())};
    if !matches!(kind,2|3){return None}
    let guid=volume_guid(letter)?;
    let disk=volume_number(letter)?;
    let class=match kind{
        2=>RemovalClass::RemovableMedia,
        3 if disk!=volume_number(system_letter()?)? && physical_usb(disk)=>RemovalClass::FixedUsb,
        _=>return None,
    };
    // Do not combine a GUID from one occupant and a disk from another.
    if unsafe{GetDriveTypeW(rootw.as_ptr())}!=kind||volume_guid(letter).as_ref()!=Some(&guid)||volume_number(letter)!=Some(disk){return None}
    Some(RemovalStamp{letter,guid,disk,class})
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

// FindVolume returns GUID roots with a trailing slash. Only an exact
// canonical GUID root may be converted into a volume device handle path.
fn normalized_guid(raw:&[u16])->Option<String>{
    let name=String::from_utf16(raw).ok()?.to_ascii_lowercase();
    let guid=name.strip_prefix(r"\\?\volume{")?.strip_suffix("}\\")?;
    if guid.len()!=36 || !guid.bytes().enumerate().all(|(i,c)|{
        if matches!(i,8|13|18|23){c==b'-'}else{c.is_ascii_hexdigit()}
    }){return None}
    Some(format!(r"\\?\Volume{{{guid}}}\"))
}

fn volume_device_path(guid:&str)->Vec<u16>{wide(guid.trim_end_matches('\\'))}

const MAX_VOLUME_EXTENTS:usize=512;
const EXTENTS_OFFSET:usize=std::mem::offset_of!(VOLUME_DISK_EXTENTS,Extents);
const EXTENT_BYTES:usize=size_of::<DISK_EXTENT>();

fn parse_extents(bytes:&[u8])->Option<Vec<u32>>{
    let count=read_u32(bytes,0)? as usize;
    if !(1..=MAX_VOLUME_EXTENTS).contains(&count) || bytes.len()<EXTENTS_OFFSET.checked_add(count.checked_mul(EXTENT_BYTES)?)?{return None}
    let mut disks=Vec::with_capacity(count);
    for i in 0..count{
        let start=EXTENTS_OFFSET+i*EXTENT_BYTES;
        let disk=read_u32(bytes,start+std::mem::offset_of!(DISK_EXTENT,DiskNumber))?;
        let read_i64=|at:usize|->Option<i64>{Some(i64::from_le_bytes(bytes.get(at..at.checked_add(8)?)?.try_into().ok()?))};
        let offset=read_i64(start+std::mem::offset_of!(DISK_EXTENT,StartingOffset))?;
        let length=read_i64(start+std::mem::offset_of!(DISK_EXTENT,ExtentLength))?;
        if disk==u32::MAX||offset<0||length<=0||offset.checked_add(length).is_none(){return None}
        disks.push(disk);
    }
    Some(disks)
}

fn volume_extents(guid:&str)->Option<Vec<u32>>{
    let h=open_disk(&volume_device_path(guid))?;
    let mut bytes=vec![0u8;EXTENTS_OFFSET+MAX_VOLUME_EXTENTS*EXTENT_BYTES];
    let mut got=0u32;
    let ok=unsafe{DeviceIoControl(h.0,IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,null(),0,bytes.as_mut_ptr().cast(),bytes.len() as u32,&mut got,null_mut())};
    if ok==0{return None}
    parse_extents(bytes.get(..got as usize)?)
}

#[derive(Default)]
struct VolumeWalk{seen:HashSet<String>,selected:bool,windows:bool}

impl VolumeWalk{
    fn inspect(&mut self,guid:String,disks:Option<&[u32]>,kind:u32,selected:&str,windows:&str,target:u32)->Result<(),String>{
        if !self.seen.insert(guid.clone()){return Err("Volume enumeration returned a duplicate; removal refused.".into())}
        // Never skip either required volume, even if its reported type changed.
        let disks=match disks{
            Some(d) if !d.is_empty()=>d,
            None if guid!=selected && guid!=windows && matches!(kind,4|5|6)=>return Ok(()),
            _=>return Err("An enumerated volume could not be mapped to its disks; removal refused.".into()),
        };
        if guid==windows{
            if disks.contains(&target){return Err("The selected disk contains the Windows system volume.".into())}
            self.windows=true;
        }
        if guid==selected{
            if disks!=&[target]{return Err("The selected volume does not map to exactly one extent on the reviewed disk.".into())}
            self.selected=true;
        }else if disks.contains(&target){
            return Err("This USB disk also contains another volume, possibly without a drive letter. Use system safe removal for the whole device.".into())
        }
        Ok(())
    }

    fn finish(self)->Result<(),String>{
        if self.selected && self.windows{Ok(())}else{Err("The selected or Windows volume disappeared during enumeration; removal refused.".into())}
    }
}

struct VolumeFind(HANDLE);
impl Drop for VolumeFind{
    fn drop(&mut self){if self.0!=INVALID_HANDLE_VALUE{unsafe{FindVolumeClose(self.0);}}}
}

fn check_fixed_volume_topology(target:&RemovalStamp)->Result<(),String>{
    if target.class!=RemovalClass::FixedUsb{return Ok(())}
    let selected=normalized_guid(&target.guid).ok_or("The selected volume has no valid GUID.")?;
    let windows=system_letter().and_then(volume_guid).and_then(|g|normalized_guid(&g)).ok_or("The Windows volume has no valid GUID.")?;
    if selected==windows{return Err("The selected volume contains Windows.".into())}
    let mut buf=[0u16;128];
    let find=VolumeFind(unsafe{FindFirstVolumeW(buf.as_mut_ptr(),buf.len() as u32)});
    if find.0==INVALID_HANDLE_VALUE{return Err("Volume enumeration failed; removal refused.".into())}
    let mut walk=VolumeWalk::default();
    for _ in 0..1024{
        let guid=buf.iter().position(|&c|c==0).and_then(|n|normalized_guid(&buf[..n])).ok_or("Volume enumeration returned an invalid GUID.")?;
        let kind=unsafe{GetDriveTypeW(wide(&guid).as_ptr())};
        let disks=volume_extents(&guid);
        walk.inspect(guid,disks.as_deref(),kind,&selected,&windows,target.disk)?;
        buf.fill(0);
        if unsafe{FindNextVolumeW(find.0,buf.as_mut_ptr(),buf.len() as u32)}==0{
            if unsafe{GetLastError()}==ERROR_NO_MORE_FILES{return walk.finish()}
            return Err("Volume enumeration was incomplete; removal refused.".into())
        }
    }
    Err("Volume enumeration exceeded the safety bound; removal refused.".into())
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
    let live=capture(root).ok_or("Only a mounted, identifiable removable-media or verified USB disk can be removed.")?;
    if &live!=reviewed{return Err("The selected device changed. Refresh the drive list and try again.".into())}
    check_visible_topology(reviewed)?;
    check_fixed_volume_topology(reviewed)?;
    let disk=reviewed.disk;
    let node=exact_disk_node(disk).ok_or("No unique disk interface matched this volume.")?;
    let id=devnode_id(node).ok_or("The removable device has disappeared.")?;
    // Repeat the visible-volume, fixed-USB extent and system-disk checks as late as possible.
    // PnP validation remains authoritative for external applications/mounts.
    check_visible_topology(reviewed)?;
    check_fixed_volume_topology(reviewed)?;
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
        assert_ne!(stamp,RemovalStamp::demo_fixed_usb('E'));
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
    fn only_a_complete_usb_descriptor_allows_fixed_media(){
        let mut bytes=vec![0u8;size_of::<STORAGE_DEVICE_DESCRIPTOR>()+16];
        let len=bytes.len() as u32;
        bytes[..4].copy_from_slice(&(size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32).to_le_bytes());
        bytes[4..8].copy_from_slice(&len.to_le_bytes());
        bytes[BUS_OFFSET..BUS_OFFSET+4].copy_from_slice(&(BusTypeUsb as u32).to_le_bytes());
        assert!(descriptor_is_usb(&bytes));
        assert!(!descriptor_is_usb(&bytes[..bytes.len()-1]));
        bytes[BUS_OFFSET..BUS_OFFSET+4].copy_from_slice(&0u32.to_le_bytes());
        assert!(!descriptor_is_usb(&bytes));
        bytes[BUS_OFFSET..BUS_OFFSET+4].copy_from_slice(&(BusTypeUsb as u32).to_le_bytes());
        bytes[..4].copy_from_slice(&4u32.to_le_bytes());
        assert!(!descriptor_is_usb(&bytes));
        bytes[..4].copy_from_slice(&len.to_le_bytes());
        bytes[4..8].copy_from_slice(&(u32::MAX).to_le_bytes());
        assert!(!descriptor_is_usb(&bytes));
    }

    #[test]
    fn volume_guids_are_canonical_and_only_open_as_volume_devices(){
        let root=r"\\?\Volume{ABCD1234-1234-5678-9ABC-0123456789AB}\";
        let guid=normalized_guid(&root.encode_utf16().collect::<Vec<_>>()).unwrap();
        assert_eq!(guid,r"\\?\Volume{abcd1234-1234-5678-9abc-0123456789ab}\");
        assert_eq!(volume_device_path(&guid),wide(r"\\?\Volume{abcd1234-1234-5678-9abc-0123456789ab}"));
        for bad in [r"\\.\PhysicalDrive0",r"\\?\Volume{xyz}\",r"\\?\Volume{abcd1234-1234-5678-9abc-0123456789ab}\extra",r"E:\"]{
            assert!(normalized_guid(&bad.encode_utf16().collect::<Vec<_>>()).is_none());
        }
    }

    #[test]
    fn volume_extent_decoder_requires_every_reported_extent(){
        let mut bytes=vec![0u8;EXTENTS_OFFSET+2*EXTENT_BYTES];
        bytes[..4].copy_from_slice(&2u32.to_le_bytes());
        for (i,disk) in [7u32,8].into_iter().enumerate(){
            let start=EXTENTS_OFFSET+i*EXTENT_BYTES;
            let at=start+std::mem::offset_of!(DISK_EXTENT,DiskNumber);
            bytes[at..at+4].copy_from_slice(&disk.to_le_bytes());
            let at=start+std::mem::offset_of!(DISK_EXTENT,ExtentLength);
            bytes[at..at+8].copy_from_slice(&4096i64.to_le_bytes());
        }
        assert_eq!(parse_extents(&bytes),Some(vec![7,8]));
        assert!(parse_extents(&bytes[..bytes.len()-1]).is_none());
        bytes[..4].copy_from_slice(&0u32.to_le_bytes());
        assert!(parse_extents(&bytes).is_none());
        bytes[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_extents(&bytes).is_none());
    }

    #[test]
    fn fixed_usb_walk_requires_both_volumes_and_rejects_hidden_siblings(){
        let mut walk=VolumeWalk::default();
        let inspect=|w:&mut VolumeWalk,g:&str,d:Option<&[u32]>,kind|w.inspect(g.into(),d,kind,"selected","windows",7);
        assert!(inspect(&mut walk,"windows",Some(&[0,1]),3).is_ok());
        assert!(inspect(&mut walk,"selected",Some(&[7]),3).is_ok());
        assert!(inspect(&mut walk,"optical",None,5).is_ok());
        assert!(walk.finish().is_ok());

        assert!(VolumeWalk::default().finish().is_err());
        assert!(inspect(&mut VolumeWalk::default(),"windows",Some(&[0,7]),3).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"selected",Some(&[7,8]),3).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"hidden",Some(&[8,7]),0).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"hidden",None,0).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"selected",None,5).is_err());
        let mut walk=VolumeWalk::default();
        assert!(inspect(&mut walk,"selected",Some(&[7]),3).is_ok());
        assert!(inspect(&mut walk,"selected",Some(&[7]),3).is_err());
        assert!(walk.finish().is_err());
    }
    #[test]
    fn veto_never_claims_success(){
        assert!(veto_reason(5).contains("still using"));
        assert!(veto_reason(12).contains("permission"));
        assert!(veto_reason(-1).contains("did not approve"));
    }
}
