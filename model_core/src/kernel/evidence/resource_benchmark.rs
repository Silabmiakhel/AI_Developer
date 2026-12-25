//! Test-only throughput benchmark; batch percentiles, not individual request latency.
use super::resource_ledger::ResourceLedger;
use std::{sync::{Arc,Mutex,Barrier},time::Instant,hint::black_box};

struct Locked { limit:usize, state:Mutex<(usize,usize)> }
struct Lease { ledger:Arc<Locked>, bytes:usize }
impl Locked {
    fn reserve(self:&Arc<Self>,bytes:usize)->Option<Lease>{
        let mut s=self.state.lock().unwrap();
        match s.0.checked_add(bytes).filter(|&v|v<=self.limit){
            Some(v)=>{s.0=v;Some(Lease{ledger:Arc::clone(self),bytes})}
            None=>{s.1=s.1.saturating_add(1);None}
        }
    }
}
impl Drop for Lease {
    fn drop(&mut self){self.ledger.state.lock().unwrap().0-=self.bytes;}
}
fn batch<F:Fn()->bool+Sync>(threads:usize,iterations:usize,attempt:F)->(u128,usize){
    let ready=Barrier::new(threads+1);
    let start=Barrier::new(threads+1);
    let end=Barrier::new(threads+1);
    std::thread::scope(|scope|{
        let mut handles=Vec::new();
        for _ in 0..threads{
            let (a,b,c,f)=(&ready,&start,&end,&attempt);
            handles.push(scope.spawn(move||{
                a.wait();b.wait();
                let mut accepted=0;
                for _ in 0..iterations{accepted+=usize::from(black_box(f()));}
                c.wait();
                accepted
            }));
        }
        ready.wait();
        let t=Instant::now();
        start.wait();end.wait();
        let elapsed=t.elapsed().as_nanos();
        let accepted=handles.into_iter().map(|h|h.join().unwrap()).sum();
        (elapsed,accepted)
    })
}
#[test]
#[ignore]
fn benchmark_resource_ledger(){
    const ITER:usize=20000;
    println!("RESOURCE_BENCH,threads,scenario,engine,attempts,p50_batch_ns,p95_batch_ns,accepted_total,denied_total");
    for threads in [1,2,4,8,16]{
        for (scenario,limit) in [("accept",threads*64),("deny",0),("mixed",64)]{
            let mut times=[Vec::new(),Vec::new()];
            let mut accepted=[0usize;2];
            for round in 0..12{
                for offset in 0..2{
                    let mode=(round+offset)%2;
                    let (ns,ok,denied)=if mode==0{
                        let l=ResourceLedger::new(limit);
                        let (ns,ok)=batch(threads,ITER,||l.reserve(black_box(64)).is_some());
                        assert_eq!(l.reserved(),0);
                        (ns,ok,l.denied())
                    }else{
                        let l=Arc::new(Locked{limit,state:Mutex::new((0,0))});
                        let (ns,ok)=batch(threads,ITER,||l.reserve(black_box(64)).is_some());
                        let s=l.state.lock().unwrap();
                        assert_eq!(s.0,0);
                        (ns,ok,s.1)
                    };
                    assert_eq!(ok+denied,threads*ITER);
                    if scenario=="accept"{assert_eq!(denied,0);}
                    if scenario=="deny"{assert_eq!(ok,0);}
                    if round>=2{times[mode].push(ns);accepted[mode]+=ok;}
                }
            }
            for mode in 0..2{
                times[mode].sort_unstable();
                let attempts=threads*ITER;
                println!("RESOURCE_BENCH,{threads},{scenario},{},{attempts},{},{},{},{}",["atomic","mutex"][mode],times[mode][4],times[mode][9],accepted[mode],attempts*10-accepted[mode]);
            }
        }
    }
}
