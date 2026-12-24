use moka::sync::Cache;
use std::{sync::{Arc, Barrier}, time::{Duration, Instant}, thread};
use sysinfo::{System, ProcessesToUpdate};

fn percentile(v: &[f64], p: f64) -> f64 {
    v[((v.len() as f64*p).ceil() as usize).clamp(1,v.len())-1]
}
fn main() -> Result<(), String> {
    println!("capacity,threads,workload,operations,hit_rate,p50_ns,p95_ns,p99_ns,p999_ns,ops_sec,rss_bytes,cpu_percent");
    let pid = sysinfo::get_current_pid().map_err(|e| e.to_string())?;
    let mut sys = System::new();
    for capacity in [100u64,1000,10000] {
        for threads in [1usize,2,4] {
            for workload in ["hit","miss","insert","invalidate","mixed"] {
                let cache = Cache::builder().max_capacity(capacity).time_to_live(Duration::from_secs(60)).build();
                for i in 0..capacity { cache.insert(i,i); }
                cache.run_pending_tasks();
                let barrier = Arc::new(Barrier::new(threads+1));
                let mut handles = Vec::new();
                sys.refresh_processes(ProcessesToUpdate::Some(&[pid]),true);
                for t in 0..threads {
                    let c = cache.clone(); let b = barrier.clone();
                    handles.push(thread::spawn(move || {
                        let mut times = Vec::new(); let mut hits=0u64; let mut reads=0u64;
                        b.wait();
                        let start=Instant::now();
                        let mut i=0u64;
                        while start.elapsed()<Duration::from_secs(2) {
                            let key=(i.wrapping_mul(7919).wrapping_add(t as u64))%capacity;
                            let op=if workload=="mixed" { if i%10<8 {"hit"} else if i%10==8 {"miss"} else {"insert"} } else {workload};
                            let now=Instant::now();
                            match op {
                                "hit" => {reads+=1; if c.get(&key).is_some(){hits+=1;}},
                                "miss" => {reads+=1; if c.get(&(key+capacity)).is_some(){hits+=1;}},
                                "insert" => {c.insert(key,key);},
                                _ => {c.invalidate(&key);},
                            }
                            if i%64==0 {times.push(now.elapsed().as_secs_f64()*1e9);}
                            i+=1;
                        }
                        (times,hits,reads,i)
                    }));
                }
                let start=Instant::now(); barrier.wait();
                let mut times=Vec::new(); let(mut hits,mut reads,mut ops)=(0u64,0u64,0u64);
                for h in handles {let (v,a,b,c)=h.join().map_err(|_|"worker panic")?;times.extend(v);hits+=a;reads+=b;ops+=c;}
                let elapsed=start.elapsed().as_secs_f64();
                sys.refresh_processes(ProcessesToUpdate::Some(&[pid]),true);
                let p=sys.process(pid).ok_or("process unavailable")?;
                times.sort_by(f64::total_cmp);
                let rate=if reads==0 {"NA".into()}else{format!("{:.6}",hits as f64/reads as f64)};
                println!("{capacity},{threads},{workload},{ops},{rate},{:.1},{:.1},{:.1},{:.1},{:.1},{},{:.2}",percentile(&times,0.5),percentile(&times,0.95),percentile(&times,0.99),percentile(&times,0.999),ops as f64/elapsed,p.memory(),p.cpu_usage());
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn invalidation_and_capacity() {
        let c=Cache::builder().max_capacity(2).build();
        c.insert(1,1); assert_eq!(c.get(&1),Some(1)); c.invalidate(&1); assert_eq!(c.get(&1),None);
        for i in 0..10 {c.insert(i,i);} c.run_pending_tasks(); assert!(c.entry_count()<=2);
    }
    #[test] fn expiration() {
        let c=Cache::builder().time_to_live(Duration::from_millis(20)).build();
        c.insert(1,1); thread::sleep(Duration::from_millis(100)); assert_eq!(c.get(&1),None);
    }
}
