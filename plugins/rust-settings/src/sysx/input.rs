//! Precision Touchpad V1, Windows 11 24H2+. Keep all unrelated settings intact.
use windows_sys::Win32::UI::WindowsAndMessaging::SystemParametersInfoW as spi;

fn touchpad() -> Option<[u32;11]> {
    let mut data=[0u32;11];
    data[0]=1;
    // Two bitfields follow version, contact count and legacy capabilities.
    let ok=unsafe { spi(0xae,44,data.as_mut_ptr().cast(),0) };
    (ok!=0 && data[0]==1 && data[3]&1!=0).then_some(data)
}

fn access(id:u8)->Option<u32>{
    match id { 16=>Some(0x100a),17=>Some(0x1042),18=>Some(0x1020),_=>None }
}

pub fn read(id:u8)->Option<bool>{
    if let Some(get)=access(id){
        let mut flag=0i32;
        return (unsafe{spi(get,0,(&mut flag as *mut i32).cast(),0)}!=0).then_some(flag!=0)
    }
    matches!(id,0|2|3|4|5|7|8|9).then(||touchpad().map(|v|v[4]&(1<<id)!=0)).flatten()
}

pub fn change(id:u8,value:bool)->bool {
    let ok=if let Some(get)=access(id){
        unsafe { spi(get+1,0,(value as usize) as *mut _,3) }
    }else{
        if !matches!(id,0|2|3|4|5|7|8|9){return false}
        let Some(mut data)=touchpad() else{return false};
        data[4]=(data[4]&!(1<<id))|((value as u32)<<id);
        unsafe { spi(0xaf,44,data.as_mut_ptr().cast(),3) }
    };
    ok!=0 && read(id)==Some(value)
}

pub fn account()->Vec<(String,String)>{
    use windows_sys::Win32::NetworkManagement::NetManagement::{NetUserEnum,NetApiBufferFree,USER_INFO_0};
    let mut rows=Vec::new();
    if let Ok(name)=std::env::var("USERNAME"){
        let domain=std::env::var("USERDOMAIN").unwrap_or_default();
        rows.push(("Signed in".into(),format!(r"{domain}\{name}")));
    }
    let mut data: *mut u8=std::ptr::null_mut();
    let (mut count,mut total)=(0,0);
    // Local normal accounts only. No credential, password or domain queries.
    unsafe{
        let code=NetUserEnum(std::ptr::null(),0,2,&mut data,65536,&mut count,&mut total,std::ptr::null_mut());
        if !data.is_null(){
            if code==0 || code==234 {
                for i in 0..count.min(128){
                    let name=(*data.cast::<USER_INFO_0>().add(i as usize)).usri0_name;
                    if name.is_null(){continue}
                    let mut len=0;
                    while len<256 && *name.add(len)!=0 {len+=1}
                    rows.push(("Local account".into(),String::from_utf16_lossy(std::slice::from_raw_parts(name,len))));
                }
            }
            NetApiBufferFree(data.cast());
        }
        if code!=0 || total>128 { rows.push(("Local accounts".into(),"List unavailable or incomplete".into())); }
    }
    rows
}
