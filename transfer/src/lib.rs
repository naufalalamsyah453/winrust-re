//! Independent Windows-oriented scheduler. No cpx code is embedded.
use std::{fs,io,path::PathBuf,sync::{Mutex,atomic::{AtomicUsize,Ordering::Relaxed}}};
pub type Entry=(PathBuf,PathBuf,Option<u64>);
pub fn worker_count(seek:bool, files:usize,bytes:u64)->usize{
    if seek||files<2{return 1}
    let n=std::thread::available_parallelism().map_or(4,|n|n.get());
    let average=bytes/(files.max(1) as u64);
    let limit=if average>=64<<20{3}else if average>=4<<20{6}else{16};
    n.clamp(1,limit).min(files)
}
/// Parallel breadth-first scan; parent directories precede their children.
/// Reparse directories are never followed.
pub fn scan(roots:&[(PathBuf,PathBuf)],workers:usize,keep:impl Fn()->bool+Sync)->io::Result<(Vec<Entry>,Vec<PathBuf>)>{
    let mut pending=roots.to_vec();let mut out=Vec::new();let mut links=Vec::new();
    while !pending.is_empty(){
        if !keep(){return Err(io::Error::new(io::ErrorKind::Interrupted,"Cancelled"))}
        let n=workers.max(1).min(pending.len());let next=AtomicUsize::new(0);
        type Batch=(Vec<Entry>,Vec<(PathBuf,PathBuf)>,Vec<PathBuf>);
        let batches=Mutex::new(Vec::<io::Result<Batch>>::new());
        std::thread::scope(|s|{
            for _ in 0..n{s.spawn(||{
                let r=(||{
                    let(mut entries,mut children,mut skipped)=(Vec::new(),Vec::new(),Vec::new());
                    loop{
                        let i=next.fetch_add(1,Relaxed);
                        let Some((src,rel))=pending.get(i)else{break};
                        if !keep(){return Err(io::Error::new(io::ErrorKind::Interrupted,"Cancelled"))}
                        let md=fs::symlink_metadata(src)?;
                        #[cfg(windows)]
                        let reparse={use std::os::windows::fs::MetadataExt;md.file_attributes()&0x400!=0};
                        #[cfg(not(windows))]
                        let reparse=md.file_type().is_symlink();
                        if reparse && (md.is_dir()||fs::metadata(src).is_ok_and(|m|m.is_dir())){
                            skipped.push(src.clone());continue
                        }
                        if md.is_dir(){
                            entries.push((src.clone(),rel.clone(),None));
                            for e in fs::read_dir(src)?{let e=e?;children.push((e.path(),rel.join(e.file_name())));}
                        }else{entries.push((src.clone(),rel.clone(),Some(fs::metadata(src).map_or(md.len(),|m|m.len()))));}
                    }Ok((entries,children,skipped))
                })();batches.lock().unwrap().push(r);
            });}
        });
        pending=Vec::new();
        for batch in batches.into_inner().unwrap(){let(a,b,c)=batch?;out.extend(a);pending.extend(b);links.extend(c);}
    }Ok((out,links))
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn scheduler_bounds(){assert_eq!(worker_count(true,1000,1000),1);assert_eq!(worker_count(false,1,0),1);assert!(worker_count(false,100,100)<=16);assert!(worker_count(false,100,100<<30)<=3);}
    #[test]fn scan_parent_first_and_cancellable(){
        let p=std::env::temp_dir().join(format!("wr-transfer-scan-{}",std::process::id()));
        let _=fs::remove_dir_all(&p);fs::create_dir_all(p.join("a/b")).unwrap();fs::write(p.join("a/b/f"),b"hello").unwrap();
        let roots=vec![(p.clone(),PathBuf::from("out"))];
        let (a,l)=scan(&roots,4,||true).unwrap();assert!(l.is_empty());assert_eq!(a.len(),4);assert_eq!(a.last().unwrap().2,Some(5));assert!(scan(&roots,4,||false).is_err());let _=fs::remove_dir_all(p);
    }
}
