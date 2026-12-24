#[path="../faiss.rs"] mod faiss;
#[path="../fast_aq_snapshot.rs"] mod fast_aq_snapshot;
use faiss::FaissStore;
#[path = "../faiss/validation.rs"]
mod validation;
use validation::deterministic_vectors;
use fast_aq_snapshot::{fingerprint,save_to,load_from};
use std::{fs,path::PathBuf,time::{Instant,SystemTime,UNIX_EPOCH}};
struct Scratch(PathBuf);
impl Drop for Scratch { fn drop(&mut self) { let _=fs::remove_dir_all(&self.0); } }
fn main()->Result<(),String>{
    let base=std::env::args_os().nth(1).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir=base.join(format!("madar-bench-snapshot-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e|e.to_string())?.as_nanos()));
    fs::create_dir(&dir).map_err(|e|e.to_string())?;
    let scratch=Scratch(dir);
    eprintln!("Benchmark directory: {}",scratch.0.display());
    println!("vectors,dim,trial,build_ms,save_ms,verified_restore_ms,speedup,bytes,queries_equal,corruption_rejected");
    for n in [100usize,1000,10000] {
        let dim=384;
        let vectors=deterministic_vectors(n,dim,42);
        let ids:Vec<String>=(0..n).map(|i|format!("question-{i}")).collect();
        for trial in 0..5 {
            let key=fingerprint(&format!("synthetic-v1-{trial}"),&ids);
            let start=Instant::now();
            let mut index=FaissStore::new(dim)?;
            index.add(&vectors,&ids)?;
            let build=start.elapsed().as_secs_f64()*1000.;
            let start=Instant::now(); save_to(&scratch.0,&key,&index)?;
            let save=start.elapsed().as_secs_f64()*1000.;
            let start=Instant::now();
            let restored=load_from(&scratch.0,&key,&ids).ok_or("verified restore failed")?;
            let restore=start.elapsed().as_secs_f64()*1000.;
            let mut equal=true;
            for i in 0..100 {
                let q=deterministic_vectors(1,dim,1000+i);
                let a=index.search(&q,2)?;let b=restored.search(&q,2)?;
                equal &= a.len()==b.len() && a.iter().zip(&b).all(|(x,y)|x.0==y.0 && (x.1-y.1).abs()<=1e-5*(1.+x.1.abs()));
            }
            let folder=scratch.0.join(&key);
            let mut bytes=0u64;
            for entry in fs::read_dir(&folder).map_err(|e|e.to_string())? {
                bytes+=entry.map_err(|e|e.to_string())?.metadata().map_err(|e|e.to_string())?.len();
            }
            // Corrupt only the isolated benchmark copy, never production data.
            fs::write(folder.join("checksums"),"invalid").map_err(|e|e.to_string())?;
            let rejected=load_from(&scratch.0,&key,&ids).is_none();
            println!("{n},{dim},{trial},{build:.3},{save:.3},{restore:.3},{:.4},{bytes},{equal},{rejected}",build/restore.max(f64::EPSILON));
            if !equal || !rejected {return Err("snapshot correctness check failed".into());}
        }
    }
    Ok(())
}
