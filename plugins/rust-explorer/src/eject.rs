//! Conservative safe removal of a selected removable or verified fixed USB disk. Only an exact
//! disk interface is allowed; never walk up to a USB controller/hub, force
//! a dismount, disable a devnode or ignore a PnP veto.
use std::{collections::HashSet, path::Path, ptr::{null,null_mut}, sync::{Arc,atomic::{AtomicBool,Ordering}}};
use winrust_ui::{core::App, frame::{Button,Cx,Frame,Id,Mods}, gfx::{Align,Canvas,Font,Rect}, widgets::{button::{button,Kind},look}, window::{Options,run as run_window}};
use windows_sys::Win32::{
    Devices::DeviceAndDriverInstallation::*,
    Foundation::{CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE, ERROR_NO_MORE_FILES},
    Storage::FileSystem::{CreateFileW, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetDriveTypeW, GetLogicalDrives, GetVolumeNameForVolumeMountPointW, GetVolumePathNamesForVolumeNameW, BusTypeUsb, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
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

fn mount_guid(path:&str)->Option<Vec<u16>>{
    let mut out=[0u16;128];
    let root=wide(path);
    let ok=unsafe{GetVolumeNameForVolumeMountPointW(root.as_ptr(),out.as_mut_ptr(),out.len() as u32)};
    if ok==0{return None}
    let n=out.iter().position(|&v|v==0)?;
    (n>0).then(||out[..n].to_vec())
}

fn volume_guid(letter:char)->Option<Vec<u16>>{mount_guid(&format!("{letter}:\\"))}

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

fn inspect_visible(target:&RemovalStamp,other:char,kind:u32,number:Option<u32>,guid:Option<&str>,expected:Option<&str>)->Result<(),String>{
    if let Some(expected)=expected{
        if matches!(kind,2|3)&&number==Some(target.disk)&&guid==Some(expected){return Ok(())}
        return Err(format!("Reviewed drive {other}: changed; removal refused."))
    }
    match kind {
        2|3=>match number {
            Some(disk) if disk==target.disk=>Err(format!("Unexpected drive {other}: on this device; removal refused.")),
            Some(_)=>Ok(()),
            None=>Err(format!("Cannot identify the disk for {other}:; safe removal refused.")),
        },
        4|5|6=>Ok(()),
        _=>Err(format!("Drive {other}: has an unknown type; safe removal refused.")),
    }
}

fn check_visible_topology(target:&RemovalStamp,members:&[VolumeMember])->Result<(),String>{
    let sys=system_letter().ok_or("Windows drive could not be identified; removal refused.")?;
    let system_disk=volume_number(sys).ok_or("Windows disk could not be identified; removal refused.")?;
    if target.disk==system_disk{return Err("The selected device contains the Windows system volume.".into())}
    let mask=unsafe{GetLogicalDrives()};
    if mask==0{return Err("The drive list changed; removal refused.".into())}
    let selected=normalized_guid(&target.guid).ok_or("Invalid selected GUID.")?;
    if expected_guid(members,target.letter)!=Some(selected.as_str()){return Err("The selected drive letter is not part of the reviewed volume list.".into())}
    for i in 0..26{
        let other=(b'A'+i as u8) as char;
        let expected=expected_guid(members,other);
        if mask&(1u32<<i)==0{
            if expected.is_some(){return Err(format!("Reviewed drive {other}: disappeared; removal refused."))}
            continue
        }
        let kind=unsafe{GetDriveTypeW(wide(&format!("{other}:\\")).as_ptr())};
        let disk=if matches!(kind,2|3){volume_number(other)}else{None};
        let guid=if expected.is_some(){volume_guid(other).and_then(|g|normalized_guid(&g))}else{None};
        inspect_visible(target,other,kind,disk,guid.as_deref(),expected)?;
    }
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

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Extent{disk:u32,offset:i64,length:i64}

fn parse_extents(bytes:&[u8])->Option<Vec<Extent>>{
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
        disks.push(Extent{disk,offset,length});
    }
    Some(disks)
}

fn volume_extents(guid:&str)->Option<Vec<Extent>>{
    let h=open_disk(&volume_device_path(guid))?;
    let mut bytes=vec![0u8;EXTENTS_OFFSET+MAX_VOLUME_EXTENTS*EXTENT_BYTES];
    let mut got=0u32;
    let ok=unsafe{DeviceIoControl(h.0,IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,null(),0,bytes.as_mut_ptr().cast(),bytes.len() as u32,&mut got,null_mut())};
    if ok==0{return None}
    parse_extents(bytes.get(..got as usize)?)
}

const MAX_REVIEW_VOLUMES:usize=8;
const MAX_REVIEW_PATHS:usize=4;
const MAX_PATH_CHARS:usize=42;

#[derive(Clone,Debug,PartialEq,Eq)]
struct VolumeMember{guid:String,extent:Extent,paths:Vec<String>}

fn expected_guid(members:&[VolumeMember],drive:char)->Option<&str>{
    members.iter().find(|m|m.paths.iter().any(|p|letter(Path::new(p))==Some(drive))).map(|m|m.guid.as_str())
}

// Accept only complete, short, unambiguous mount paths that fit the review.
// Longer or non-ASCII names are deliberately refused until a scrolling full-path review exists.
fn valid_mount_path(path:&str)->bool{
    let b=path.as_bytes();
    if b.len()<3||b.len()>MAX_PATH_CHARS||!b[0].is_ascii_alphabetic()||b[1]!=b':'||b[2]!=b'\\'||!path.ends_with('\\'){return false}
    if !b[3..].iter().all(|c|c.is_ascii_graphic()||*c==b' ')||path[3..].chars().any(|c|matches!(c,'/'|':'|'*'|'?'|'"'|'<'|'>'|'|')){return false}
    if b.len()==3{return true}
    path[3..path.len()-1].split('\\').all(|p|!p.is_empty()&&p!="."&&p!=".."&&!p.ends_with(['.',' ']))
}

fn parse_mount_paths(raw:&[u16])->Option<Vec<String>>{
    if raw==&[0]||raw==&[0,0]{return Some(Vec::new())}
    if !raw.ends_with(&[0,0]){return None}
    let mut paths=Vec::new();
    for part in raw[..raw.len()-2].split(|&c|c==0){
        let path=String::from_utf16(part).ok()?;
        if paths.len()>=MAX_REVIEW_PATHS||!valid_mount_path(&path)||paths.iter().any(|p:&String|p.eq_ignore_ascii_case(&path)){return None}
        paths.push(path);
    }
    paths.sort();
    Some(paths)
}

fn mount_paths(guid:&str)->Result<Vec<String>,String>{
    let mut raw=[0u16;2048];
    let mut len=0u32;
    let ok=unsafe{GetVolumePathNamesForVolumeNameW(wide(guid).as_ptr(),raw.as_mut_ptr(),raw.len() as u32,&mut len)};
    if ok==0{return Err("Could not enumerate all mount paths; removal refused.".into())}
    let paths=raw.get(..len as usize).and_then(parse_mount_paths).ok_or("The mount paths cannot be reviewed completely. Use system safe removal.")?;
    for p in &paths{
        if mount_guid(p).and_then(|g|normalized_guid(&g)).as_deref()!=Some(guid){return Err("A mount path changed or is ambiguous; removal refused.".into())}
    }
    Ok(paths)
}

#[derive(Default)]
struct VolumeWalk{seen:HashSet<String>,selected:bool,windows:bool,members:Vec<VolumeMember>}

impl VolumeWalk{
    fn inspect(&mut self,guid:String,extents:Option<&[Extent]>,kind:u32,selected:&str,windows:&str,target:u32)->Result<(),String>{
        if !self.seen.insert(guid.clone()){return Err("Volume enumeration returned a duplicate; removal refused.".into())}
        let extents=match extents{
            Some(d) if !d.is_empty()=>d,
            None if guid!=selected && guid!=windows && matches!(kind,4|5|6)=>return Ok(()),
            _=>return Err("An enumerated volume could not be mapped to its disks; removal refused.".into()),
        };
        let on_target=extents.iter().any(|e|e.disk==target);
        if guid==windows{
            if on_target{return Err("The selected disk contains the Windows system volume.".into())}
            self.windows=true;
        }
        if guid==selected{
            if !on_target{return Err("The selected volume no longer maps to the reviewed disk.".into())}
            self.selected=true;
        }
        if on_target{
            if extents.len()!=1{return Err("A volume spans multiple extents; use system safe removal.".into())}
            if self.members.len()>=MAX_REVIEW_VOLUMES{return Err("Too many volumes to review safely; use system safe removal.".into())}
            let extent=extents[0];
            // Refuse overlapping or duplicate extents (including alternate GUID aliases).
            if self.members.iter().any(|m|m.extent.offset<extent.offset+extent.length&&extent.offset<m.extent.offset+m.extent.length){
                return Err("Volume extents overlap; removal refused.".into())
            }
            self.members.push(VolumeMember{guid,extent,paths:Vec::new()});
        }
        Ok(())
    }

    fn finish(mut self)->Result<Vec<VolumeMember>,String>{
        if !self.selected||!self.windows{return Err("The selected or Windows volume disappeared during enumeration; removal refused.".into())}
        self.members.sort_by(|a,b|a.guid.cmp(&b.guid));
        Ok(self.members)
    }
}

struct VolumeFind(HANDLE);
impl Drop for VolumeFind{
    fn drop(&mut self){if self.0!=INVALID_HANDLE_VALUE{unsafe{FindVolumeClose(self.0);}}}
}

fn enumerate_target_volumes(target:&RemovalStamp)->Result<Vec<VolumeMember>,String>{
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
            if unsafe{GetLastError()}==ERROR_NO_MORE_FILES{
                let mut members=walk.finish()?;
                let mut all_paths=HashSet::new();
                for m in &mut members{
                    m.paths=mount_paths(&m.guid)?;
                    for p in &m.paths{
                        if !all_paths.insert(p.to_ascii_lowercase()){return Err("A mount path names multiple volumes; removal refused.".into())}
                    }
                }
                return Ok(members)
            }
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

#[derive(Clone,Debug,PartialEq,Eq)]
struct RemovalPlan{members:Vec<VolumeMember>,node:u32,id:Vec<u16>}

impl RemovalPlan{
    fn needs_review(&self,selected:char)->bool{
        self.members.len()!=1||self.members[0].paths.len()!=1||letter(Path::new(&self.members[0].paths[0]))!=Some(selected)
    }
}

fn prepare_plan(root:&Path,reviewed:&RemovalStamp)->Result<RemovalPlan,String>{
    if capture(root).as_ref()!=Some(reviewed){return Err("The selected device changed or could not be identified. Refresh and try again.".into())}
    let members=enumerate_target_volumes(reviewed)?;
    check_visible_topology(reviewed,&members)?;
    let node=exact_disk_node(reviewed.disk).ok_or("No unique disk interface matched this volume.")?;
    let id=devnode_id(node).ok_or("The removable device has disappeared.")?;
    if capture(root).as_ref()!=Some(reviewed)||exact_disk_node(reviewed.disk)!=Some(node)||devnode_id(node).as_ref()!=Some(&id){
        return Err("The selected device changed. Refresh the drive list and try again.".into())
    }
    Ok(RemovalPlan{members,node,id})
}

const CANCEL:Id=10;
const PREV:Id=11;
const NEXT:Id=12;
const EJECT_ALL:Id=13;

#[derive(Default)]
struct ReviewFlow{page:usize,seen:u16}
impl ReviewFlow{
    fn mark_drawn(&mut self){self.seen|=1u16<<self.page}
    fn next(&mut self,count:usize){
        if self.seen&(1u16<<self.page)!=0&&self.page+1<count{self.page+=1}
    }
    fn previous(&mut self){self.page=self.page.saturating_sub(1)}
    fn may_eject(&self,count:usize)->bool{
        count>0&&count<=MAX_REVIEW_VOLUMES&&self.page+1==count&&self.seen&((1u16<<count)-1)==(1u16<<count)-1
    }
}

struct EjectReview{selected:char,members:Vec<VolumeMember>,flow:ReviewFlow,layout_ok:bool,closed:bool,approved:Arc<AtomicBool>}
impl EjectReview{
    fn new(selected:char,members:Vec<VolumeMember>,approved:Arc<AtomicBool>)->Self{
        Self{selected,members,flow:ReviewFlow::default(),layout_ok:false,closed:false,approved}
    }

    fn turn_page(&mut self,forward:bool,cx:&mut Cx){
        let old=self.flow.page;
        if forward{
            if !self.layout_ok{return}
            self.flow.next(self.members.len());
        }else{self.flow.previous()}
        if self.flow.page!=old{
            // A page visited earlier still needs a fresh frame: its old fit
            // status cannot authorize a click on the newly displayed page.
            self.layout_ok=false;
            cx.invalidate();
        }
    }
}
impl App for EjectReview{
    fn title(&self)->String{"Safely remove device".into()}
    fn popup(&self)->bool{true}
    fn caption_height(&self)->f32{0.0}
    fn min_size(&self)->(f32,f32){(600.0,348.0)}
    fn draw(&mut self,c:&mut Canvas<'_>,f:&mut Frame<'_>){
        let(w,h)=f.size;
        c.fill(Rect::new(0.0,0.0,w,h),0.0,look::WELL);
        c.text_fit("Safely remove the entire device?",Rect::new(20.0,12.0,w-40.0,34.0),Font::new(23.0,600),look::T1,Align::Start);
        c.text_fit(&format!("Selected {}: • {} affected volume(s)",self.selected,self.members.len()),Rect::new(20.0,50.0,w-40.0,24.0),look::BODY,look::T1,Align::Start);
        c.text_fit("Close open files. New WinRust file operations are blocked during review.",Rect::new(20.0,76.0,w-40.0,24.0),look::BODY,look::T2,Align::Start);
        let m=&self.members[self.flow.page];
        c.text_fit(&format!("Volume {} of {}  •  {:.2} GiB",self.flow.page+1,self.members.len(),m.extent.length as f64/1073741824.0),Rect::new(20.0,112.0,w-40.0,25.0),Font::new(16.0,600),look::T1,Align::Start);
        c.text_fit(&m.guid,Rect::new(20.0,141.0,w-40.0,22.0),Font::new(13.0,400),look::T2,Align::Start);
        if m.paths.is_empty(){
            c.text_fit("No drive letter or mounted folder",Rect::new(20.0,173.0,w-40.0,24.0),look::BODY,look::T1,Align::Start);
        }else{
            for(i,p)in m.paths.iter().enumerate(){
                c.text_fit(p,Rect::new(20.0,170.0+i as f32*24.0,w-40.0,24.0),Font::new(15.0,400),look::T1,Align::Start);
            }
        }
        // Only count a page whose complete paths and GUID fit at the supported size.
        self.layout_ok=w>=600.0&&h>=348.0&&c.measure(&m.guid,Font::new(13.0,400))<=w-40.0
            &&m.paths.iter().all(|p|c.measure(p,Font::new(15.0,400))<=w-40.0);
        if self.layout_ok{self.flow.mark_drawn()}else{
            c.text_fit("Complete paths do not fit. Enlarge the window or cancel.",Rect::new(20.0,h-80.0,w-40.0,22.0),look::BODY,look::T2,Align::Start);
        }
        button(c,f,CANCEL,Rect::new(20.0,h-48.0,100.0,32.0),"Cancel",Kind::Quiet);
        if self.flow.page>0{button(c,f,PREV,Rect::new(w-345.0,h-48.0,100.0,32.0),"Back",Kind::Quiet);}
        if self.layout_ok&&self.flow.page+1<self.members.len(){
            button(c,f,NEXT,Rect::new(w-235.0,h-48.0,215.0,32.0),"Review next volume",Kind::Accent);
        }else if self.layout_ok&&self.flow.may_eject(self.members.len()){
            button(c,f,EJECT_ALL,Rect::new(w-235.0,h-48.0,215.0,32.0),"Safely remove all",Kind::Accent);
        }
    }
    fn click(&mut self,id:Id,b:Button,_:f32,_:f32,cx:&mut Cx){
        if b!=Button::Left||self.closed{return}
        match id{
            CANCEL=>{self.closed=true;cx.close_window();}
            PREV=>self.turn_page(false,cx),
            NEXT=>self.turn_page(true,cx),
            EJECT_ALL if self.layout_ok&&self.flow.may_eject(self.members.len())=>{
                self.closed=true;self.approved.store(true,Ordering::Relaxed);cx.close_window();
            }
            _=>{}
        }
    }
    fn key(&mut self,vk:u32,_:Mods,cx:&mut Cx)->bool{
        if vk==0x1b{self.closed=true;cx.close_window();true}else if vk==0x0d{true}else{false}
    }
}

fn review_all(plan:&RemovalPlan,selected:char)->bool{
    let approved=Arc::new(AtomicBool::new(false));
    let _=run_window(Box::new(EjectReview::new(selected,plan.members.clone(),approved.clone())),
        Options{class:"WinRustSafeRemoveDevice",size:(600.0,348.0),icon:0,place_file:None});
    approved.load(Ordering::Relaxed)
}

/// Called on a worker holding the shared exclusive slot through review and eject.
/// No device operation happens before all checks and any required consent.
pub(crate) fn safely_remove(root:&Path,reviewed:&RemovalStamp,_slot:&crate::jobs::ExclusiveSlot)->Result<bool,String>{
    let plan=prepare_plan(root,reviewed)?;
    if plan.needs_review(reviewed.letter)&&!review_all(&plan,reviewed.letter){return Ok(false)}
    // Re-enumerate every volume and all its mount paths, exact geometry,
    // selected stamp and device node after the user's decision.
    if prepare_plan(root,reviewed)?!=plan{return Err("The reviewed device or its volume list changed. Nothing was removed.".into())}
    let node=plan.node;
    let mut veto=0;
    let mut veto_name=[0u16;512];
    let result=unsafe{CM_Request_Device_EjectW(node,&mut veto,veto_name.as_mut_ptr(),veto_name.len() as u32,0)};
    if result==CR_SUCCESS{return Ok(true)}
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
    fn visible_drive_must_match_the_reviewed_guid_and_disk(){
        let stamp=RemovalStamp::demo('E');
        let inspect=|kind,number,guid,expected|inspect_visible(&stamp,'F',kind,number,guid,expected);
        assert!(inspect(2,Some(stamp.disk),None,None).is_err());
        assert!(inspect(3,Some(stamp.disk),Some("other"),Some("reviewed")).is_err());
        assert!(inspect(3,Some(stamp.disk+1),Some("reviewed"),Some("reviewed")).is_err());
        assert!(inspect(3,Some(stamp.disk),Some("reviewed"),Some("reviewed")).is_ok());
        assert!(inspect(3,None,None,None).is_err());
        assert!(inspect(0,None,None,None).is_err());
        assert!(inspect(3,Some(stamp.disk+1),None,None).is_ok());
        for kind in [4,5,6]{assert!(inspect(kind,None,None,None).is_ok());assert!(inspect(kind,None,None,Some("reviewed")).is_err());}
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
        assert_eq!(parse_extents(&bytes),Some(vec![Extent{disk:7,offset:0,length:4096},Extent{disk:8,offset:0,length:4096}]));
        assert!(parse_extents(&bytes[..bytes.len()-1]).is_none());
        bytes[..4].copy_from_slice(&0u32.to_le_bytes());
        assert!(parse_extents(&bytes).is_none());
        bytes[..4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_extents(&bytes).is_none());
    }

    fn ex(disk:u32,offset:i64)->Extent{Extent{disk,offset,length:4096}}

    #[test]
    fn volume_walk_collects_all_members_and_refuses_ambiguous_topology(){
        let mut walk=VolumeWalk::default();
        let inspect=|w:&mut VolumeWalk,g:&str,d:Option<&[Extent]>,kind|w.inspect(g.into(),d,kind,"selected","windows",7);
        assert!(inspect(&mut walk,"windows",Some(&[ex(0,0),ex(1,0)]),3).is_ok());
        assert!(inspect(&mut walk,"selected",Some(&[ex(7,0)]),3).is_ok());
        assert!(inspect(&mut walk,"hidden",Some(&[ex(7,4096)]),0).is_ok());
        assert!(inspect(&mut walk,"optical",None,5).is_ok());
        let volumes=walk.finish().unwrap();
        assert_eq!(volumes.iter().map(|v|v.guid.as_str()).collect::<Vec<_>>(),["hidden","selected"]);

        assert!(VolumeWalk::default().finish().is_err());
        assert!(inspect(&mut VolumeWalk::default(),"windows",Some(&[ex(0,0),ex(7,0)]),3).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"selected",Some(&[ex(7,0),ex(8,0)]),3).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"hidden",Some(&[ex(8,0),ex(7,0)]),0).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"hidden",None,0).is_err());
        assert!(inspect(&mut VolumeWalk::default(),"selected",None,5).is_err());
        let mut walk=VolumeWalk::default();
        assert!(inspect(&mut walk,"selected",Some(&[ex(7,0)]),3).is_ok());
        assert!(inspect(&mut walk,"selected",Some(&[ex(7,0)]),3).is_err());
        assert!(inspect(&mut walk,"overlap",Some(&[ex(7,2048)]),0).is_err());
        assert!(walk.finish().is_err());
    }

    #[test]
    fn enumeration_refuses_more_volumes_than_can_be_reviewed(){
        let mut walk=VolumeWalk::default();
        for i in 0..MAX_REVIEW_VOLUMES{
            assert!(walk.inspect(format!("volume{i}"),Some(&[ex(7,(i*4096) as i64)]),3,"selected","windows",7).is_ok());
        }
        assert!(walk.inspect("extra".into(),Some(&[ex(7,65536)]),3,"selected","windows",7).is_err());
    }

    #[test]
    fn mount_path_list_is_complete_bounded_and_unambiguous(){
        fn multi(paths:&[&str])->Vec<u16>{
            paths.iter().flat_map(|p|p.encode_utf16().chain([0])).chain([0]).collect()
        }
        assert_eq!(parse_mount_paths(&[0]),Some(vec![]));
        assert_eq!(parse_mount_paths(&multi(&[r"F:\",r"C:\Mount\USB\",r"E:\"])),Some(vec![r"C:\Mount\USB\".into(),r"E:\".into(),r"F:\".into()]));
        let mut partial=multi(&[r"E:\",r"F:\"]);
        partial.pop();
        assert!(parse_mount_paths(&partial).is_none());
        assert!(parse_mount_paths(&multi(&[r"E:\",r"e:\"])).is_none());
        assert!(parse_mount_paths(&multi(&[r"E:\",r"F:\",r"G:\",r"H:\",r"I:\"])).is_none());
        for bad in [r"E:",r"C:\..\USB\",r"C:\Mount\\USB\",r"\\server\share\",r"C:\ü\",r"C:\folder.\",r"C:\1234567890123456789012345678901234567890\"]{
            assert!(parse_mount_paths(&multi(&[bad])).is_none(),"{bad}");
        }
    }

    #[test]
    fn exact_volume_plan_requires_review_for_aliases_and_freezes_all_members(){
        let mut plan=RemovalPlan{members:vec![VolumeMember{guid:"selected".into(),extent:ex(7,0),paths:vec![r"E:\".into()]}],node:42,id:vec![65]};
        assert!(!plan.needs_review('E'));
        plan.members[0].paths.push(r"C:\Mount\USB\".into());
        assert!(plan.needs_review('E'));
        assert_eq!(expected_guid(&plan.members,'C'),None);
        plan.members.push(VolumeMember{guid:"hidden".into(),extent:ex(7,4096),paths:vec![]});
        let reviewed=plan.clone();
        plan.members[1].extent.offset+=4096;
        assert_ne!(plan,reviewed);
        let mut plan=reviewed.clone();
        plan.members[1].paths.push(r"F:\".into());
        assert_ne!(plan,reviewed);
        assert_eq!(expected_guid(&plan.members,'F'),Some("hidden"));
        let mut plan=reviewed.clone();plan.id.push(66);
        assert_ne!(plan,reviewed);
    }

    #[test]
    fn approval_requires_each_page_to_have_been_drawn_and_the_last_page_open(){
        let mut flow=ReviewFlow::default();
        assert!(!flow.may_eject(3));flow.next(3);assert_eq!(flow.page,0);
        flow.mark_drawn();flow.next(3);assert_eq!(flow.page,1);
        flow.next(3);assert_eq!(flow.page,1);
        flow.mark_drawn();flow.next(3);assert!(!flow.may_eject(3));
        flow.mark_drawn();assert!(flow.may_eject(3));
        flow.previous();assert!(!flow.may_eject(3));
        flow.next(3);assert!(flow.may_eject(3));
    }

    fn demo_review(count:usize)->(EjectReview,Arc<AtomicBool>){
        let choice=Arc::new(AtomicBool::new(false));
        let members=(0..count).map(|i|VolumeMember{
            guid:format!("demo-{i}"),extent:ex(7,(i*4096) as i64),paths:vec![format!("{}:\\",(b'E'+i as u8) as char)],
        }).collect();
        (EjectReview::new('E',members,choice.clone()),choice)
    }

    fn simulate_fitted_frame(review:&mut EjectReview){
        review.flow.mark_drawn();
        review.layout_ok=true;
    }

    #[test]
    fn cancel_and_nonprimary_click_never_approve_removal(){
        let (mut review,choice)=demo_review(1);
        let mut cx=Cx::default();
        review.click(EJECT_ALL,Button::Left,0.0,0.0,&mut cx);
        assert!(!choice.load(Ordering::Relaxed));
        simulate_fitted_frame(&mut review);
        review.click(EJECT_ALL,Button::Right,0.0,0.0,&mut cx);
        assert!(!choice.load(Ordering::Relaxed));
        assert!(review.key(0x0d,Mods::default(),&mut cx));
        assert!(!choice.load(Ordering::Relaxed));
        review.click(CANCEL,Button::Left,0.0,0.0,&mut cx);
        assert!(review.closed);
        // Even a queued click after cancellation cannot approve.
        review.click(EJECT_ALL,Button::Left,0.0,0.0,&mut cx);
        assert!(!choice.load(Ordering::Relaxed));

        let (mut escape,escape_choice)=demo_review(1);
        simulate_fitted_frame(&mut escape);
        assert!(escape.key(0x1b,Mods::default(),&mut Cx::default()));
        escape.click(EJECT_ALL,Button::Left,0.0,0.0,&mut Cx::default());
        assert!(!escape_choice.load(Ordering::Relaxed));

        // A separately constructed dialog starts open and unapproved.
        let (mut fresh,fresh_choice)=demo_review(1);
        assert!(!fresh.closed&&!fresh.layout_ok);
        simulate_fitted_frame(&mut fresh);
        fresh.click(EJECT_ALL,Button::Left,0.0,0.0,&mut Cx::default());
        assert!(fresh_choice.load(Ordering::Relaxed));
    }

    #[test]
    fn navigation_must_render_the_current_page_even_if_it_was_already_seen(){
        let (mut review,choice)=demo_review(2);
        let mut cx=Cx::default();
        simulate_fitted_frame(&mut review);
        review.click(NEXT,Button::Left,0.0,0.0,&mut cx);
        assert_eq!(review.flow.page,1);
        assert!(!review.layout_ok);
        review.click(EJECT_ALL,Button::Left,0.0,0.0,&mut cx);
        assert!(!choice.load(Ordering::Relaxed));
        simulate_fitted_frame(&mut review);
        assert!(review.flow.may_eject(2));
        review.click(PREV,Button::Left,0.0,0.0,&mut cx);
        assert_eq!(review.flow.page,0);
        review.click(NEXT,Button::Left,0.0,0.0,&mut cx);
        assert_eq!(review.flow.page,0,"old frame must not authorize Next");
        simulate_fitted_frame(&mut review);
        review.click(NEXT,Button::Left,0.0,0.0,&mut cx);
        assert_eq!(review.flow.page,1);
        assert!(review.flow.may_eject(2),"every page has been seen before");
        review.click(EJECT_ALL,Button::Left,0.0,0.0,&mut cx);
        assert!(!choice.load(Ordering::Relaxed),"but current layout is not verified");
        simulate_fitted_frame(&mut review);
        review.click(EJECT_ALL,Button::Left,0.0,0.0,&mut cx);
        assert!(choice.load(Ordering::Relaxed));
    }
    #[test]
    fn veto_never_claims_success(){
        assert!(veto_reason(5).contains("still using"));
        assert!(veto_reason(12).contains("permission"));
        assert!(veto_reason(-1).contains("did not approve"));
    }
}
