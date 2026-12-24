#[path="../faiss.rs"] mod faiss;
#[path="../json.rs"] mod json;
use arc_swap::ArcSwap;
use faiss::FaissStore;
use std::{sync::{Arc,Barrier},thread,time::{Instant,Duration},net::{TcpStream,SocketAddr},io::{Read,Write}};
fn request(message:&str)->Result<bool,String>{
 let addr:SocketAddr="127.0.0.1:8095".parse().map_err(|_|"invalid address")?;
 let mut s=TcpStream::connect_timeout(&addr,Duration::from_secs(5)).map_err(|e|e.to_string())?;
 s.set_read_timeout(Some(Duration::from_secs(180))).map_err(|e|e.to_string())?;
 s.set_write_timeout(Some(Duration::from_secs(5))).map_err(|e|e.to_string())?;
 let body=format!("{{\"message\":\"{}\",\"grounded\":true}}",message);
 s.write_all(format!("POST /chat HTTP/1.1\r\nHost: 127.0.0.1:8095\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).as_bytes()).map_err(|e|e.to_string())?;
 let mut raw=String::new();s.take(4*1024*1024).read_to_string(&mut raw).map_err(|e|e.to_string())?;
 let (head,body)=raw.split_once("\r\n\r\n").ok_or("invalid response")?;
 if !head.starts_with("HTTP/1.1 200")&&!head.starts_with("HTTP/1.0 200"){return Err("HTTP failure".into());}
 let j=json::Json::parse(body).ok_or("invalid JSON")?;
 if j.get_bool("ok")!=Some(true){return Err("core failure".into());}
 j.get_bool("refusal").ok_or("missing refusal flag".into())
}
fn percentile(v:&[f64],p:f64)->f64{v[((v.len() as f64*p).ceil() as usize).clamp(1,v.len())-1]}
fn index(g:u64)->Result<FaissStore,String>{
 let mut f=FaissStore::new(2)?;f.add(&[1.,0.,0.,1.],&[format!("{g}:a"),format!("{g}:b")])?;Ok(f)
}
fn swap_test()->Result<(),String>{
 let slot=Arc::new(ArcSwap::from_pointee(index(0)?));
 let barrier=Arc::new(Barrier::new(5));
 let mut readers=Vec::new();
 for _ in 0..4 {let s=slot.clone();let b=barrier.clone();readers.push(thread::spawn(move||->Result<(),String>{
 b.wait();for _ in 0..1000{let snapshot=s.load_full();let a=snapshot.search(&[1.,0.],1)?;let z=snapshot.search(&[0.,1.],1)?;
 let x=a.first().ok_or("missing hit")?.0.strip_suffix(":a").ok_or("wrong hit")?;
 let y=z.first().ok_or("missing hit")?.0.strip_suffix(":b").ok_or("wrong hit")?;
 if x!=y{return Err("mixed generation".into());}}
 Ok(())}));}
 barrier.wait();for g in 1..=100{slot.store(Arc::new(index(g)?));thread::yield_now();}
 for r in readers{r.join().map_err(|_|"reader panic")??;}
 eprintln!("Atomic snapshot stress: 4000 reader iterations, 100 publications, passed");Ok(())
}
fn main()->Result<(),String>{
 swap_test()?;
 if !std::env::args().any(|a|a=="--live"){eprintln!("Live core benchmark skipped; use --live on an isolated test instance.");return Ok(());}
 println!("threads,requests,success,refusals,errors,p50_ms,p95_ms,p99_ms,requests_sec");
 for n in [1usize,2,4]{
 let b=Arc::new(Barrier::new(n+1));let mut workers=Vec::new();
 for _ in 0..n{let b=b.clone();workers.push(thread::spawn(move||{b.wait();let mut rows=Vec::new();for q in ["How do I change my account password?","چگونه رمز عبور حساب را تغییر دهم؟"]{let t=Instant::now();let r=request(q);rows.push((t.elapsed().as_secs_f64()*1000.,r));}rows}));}
 let start=Instant::now();b.wait();let(mut times,mut ok,mut refusals,mut errors)=(Vec::new(),0,0,0);
 for w in workers{for(t,r)in w.join().map_err(|_|"worker panic")?{times.push(t);match r{Ok(v)=>{ok+=1;if v{refusals+=1;}},Err(_)=>errors+=1}}}
 times.sort_by(f64::total_cmp);
 println!("{n},{},{ok},{refusals},{errors},{:.3},{:.3},{:.3},{:.3}",times.len(),percentile(&times,0.5),percentile(&times,0.95),percentile(&times,0.99),times.len() as f64/start.elapsed().as_secs_f64());
 }
 Ok(())
}
