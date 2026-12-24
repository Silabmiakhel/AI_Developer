use std::{collections::BTreeMap,io::Read,process::{Command,Stdio},sync::{Mutex,OnceLock},thread,time::{Duration,Instant}};
#[derive(Clone)]
struct Report { status: &'static str, output:String, elapsed_ms:u128 }
#[derive(Default)]
struct State { running:bool, reports:BTreeMap<String,Report> }
static STATE:OnceLock<Mutex<State>>=OnceLock::new();
fn state()->&'static Mutex<State>{STATE.get_or_init(||Mutex::new(State::default()))}
fn binary(kind:&str)->Option<&'static str>{match kind{"faiss"=>Some("bench_fast_aq"),"moka"=>Some("bench_moka"),"snapshot"=>Some("bench_snapshot"),"multilingual"=>Some("bench_multilingual"),"concurrency"=>Some("bench_concurrency"),_=>None}}
fn drain(mut r:impl Read)->String{
 let mut out=Vec::new();let mut buf=[0u8;4096];
 loop{match r.read(&mut buf){Ok(0)|Err(_)=>break,Ok(n)=>{let keep=n.min(65536usize.saturating_sub(out.len()));out.extend_from_slice(&buf[..keep]);}}}
 String::from_utf8_lossy(&out).into_owned()
}
fn run(kind:&str,bin:&str)->Result<Report,String>{
 let exe=std::env::current_exe().map_err(|e|e.to_string())?.with_file_name(format!("{}{}",bin,std::env::consts::EXE_SUFFIX));
 if !exe.is_file(){return Err("Benchmark executable missing; build release binaries first.".into());}
 let mut cmd=Command::new(exe);
 if kind=="snapshot"{cmd.arg(std::env::var_os("MADAR_FAST_AQ_SNAPSHOT_DIR").map(std::path::PathBuf::from).unwrap_or_else(||std::path::PathBuf::from("resources/indexes/fast_aq"))); 
 let dir=std::env::var_os("MADAR_FAST_AQ_SNAPSHOT_DIR").map(std::path::PathBuf::from).unwrap_or_else(||std::path::PathBuf::from("resources/indexes/fast_aq"));std::fs::create_dir_all(dir).map_err(|e|e.to_string())?;}
 let start=Instant::now();
 let mut child=cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e|e.to_string())?;
 let stdout=child.stdout.take().ok_or("stdout unavailable")?;let stderr=child.stderr.take().ok_or("stderr unavailable")?;
 let a=thread::spawn(move||drain(stdout));let b=thread::spawn(move||drain(stderr));
 let status=loop{match child.try_wait(){Ok(Some(s))=>break if s.success(){"completed"}else{"failed"},Ok(None) if start.elapsed()<Duration::from_secs(600)=>thread::sleep(Duration::from_millis(200)),_=>{let _=child.kill();let _=child.wait();break "timeout";}}};
 let output=format!("{}\n{}",a.join().unwrap_or_default(),b.join().unwrap_or_default());
 Ok(Report{status,output,elapsed_ms:start.elapsed().as_millis()})
}
pub fn start(kind:&str)->Result<(),String>{
 let bin=binary(kind).ok_or("Unknown benchmark")?;
 let mut s=state().lock().map_err(|_|"manager unavailable")?;
 if s.running{return Err("A benchmark is already running".into());}
 s.running=true;s.reports.insert(kind.into(),Report{status:"running",output:String::new(),elapsed_ms:0});
 let key=kind.to_owned();
 let spawned=thread::Builder::new().name("benchmark-manager".into()).spawn(move||{
 let report=std::panic::catch_unwind(||run(&key,bin)).unwrap_or_else(|_|Err("Benchmark manager panic".into())).unwrap_or_else(|e|Report{status:"failed",output:e,elapsed_ms:0});
 if let Ok(mut s)=state().lock(){s.reports.insert(key,report);s.running=false;}
 });
 if spawned.is_err(){s.running=false;s.reports.insert(kind.into(),Report{status:"failed",output:"Worker start failed".into(),elapsed_ms:0});return Err("Worker start failed".into());}
 Ok(())
}
pub fn status_json()->String{
 let Ok(s)=state().lock() else{return "{\"ok\":false}".into();};
 let rows=s.reports.iter().map(|(k,r)|format!("{{\"kind\":{},\"status\":{},\"elapsed_ms\":{},\"output\":{}}}",crate::json_string(k),crate::json_string(r.status),r.elapsed_ms,crate::json_string(&r.output))).collect::<Vec<_>>().join(",");
 format!("{{\"ok\":true,\"running\":{},\"reports\":[{}]}}",s.running,rows)
}
#[cfg(test)]mod tests{use super::*;#[test]fn allowlist(){assert!(binary("../cmd").is_none());assert_eq!(binary("moka"),Some("bench_moka"));}}
