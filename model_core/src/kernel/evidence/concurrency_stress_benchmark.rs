//! BENCH-UEGDI-055: mixed concurrent requests, pinned immutable snapshots.
// Publication swaps prebuilt graph payloads; construction is outside timing.
// Shared ledger accounts request workspaces, not fixture storage.
use super::{csr_storage::CsrStorage,interning::NodeId,micro_probe_resume as affected,
 adaptive_impact_order as impact,resource_ledger::ResourceLedger,
 workspace_accounting::{dense_bfs_memory,dense_order_memory}};
use arc_swap::ArcSwap;
use std::{sync::{Arc,Barrier,atomic::{AtomicBool,Ordering}},thread,time::{Instant,Duration},hint::black_box};
const N:usize=65521;
const OPS:usize=240;
fn id(i:usize)->NodeId{NodeId::from_index(i).unwrap()}
struct Snapshot{generation:usize,graphs:Vec<CsrStorage>,expected:Vec<[Vec<NodeId>;2]>}
fn fixture(generation:usize)->Snapshot{
    let mut graphs=Vec::new();let mut expected=Vec::new();
    for (n,r) in [(17,1),(29,19),(N,65),(N,N)]{
        let mut a=vec![Vec::new();n];
        for i in 1..r{let p=if generation%2==0{i-1}else{(i-1)/2};a[p].push(id(i));}
        let g=CsrStorage::from_rows(n,r-1,n*64+64,a).unwrap();
        let b=dense_bfs_memory(n,n).unwrap().admission_bytes;
        let k=dense_order_memory(n,n).unwrap().admission_bytes;
        expected.push([g.affected_dense(id(0),n,b).unwrap(),g.impact_order_dense(id(0),n,k).unwrap()]);
        graphs.push(g);
    }
    Snapshot{generation,graphs,expected}
}
#[derive(Default)]
struct Stats{ok:Vec<u64>,denied:Vec<u64>,fallback:usize,inline:usize,dense:usize}
fn quantile(v:&mut [u64],q:usize)->String{
    if v.is_empty(){return "NA".into();}
    v.sort_unstable();v[(v.len()*q).div_ceil(100)-1].to_string()
}
#[test]
#[ignore]
fn benchmark_uegdi_055(){
    let fixtures=[Arc::new(fixture(0)),Arc::new(fixture(1))];
    let full=dense_order_memory(N,N).unwrap().admission_bytes;
    println!("BENCH-UEGDI-055,workers,budget,mode,operation,fixture,attempts,success,denied,fallback,inline,dense,p50_success_ns,p95_success_ns,p50_denied_ns,p95_denied_ns,denial_pct,fallback_pct");
    for workers in [1usize,4,8,16]{for budget in [full*workers,full, dense_bfs_memory(N,N).unwrap().admission_bytes-1]{
        for adaptive in [true,false]{
            let ledger=ResourceLedger::new(budget);
            let published=ArcSwap::from(Arc::clone(&fixtures[0]));
            let start_gate=Barrier::new(workers+2);
            let stop=AtomicBool::new(false);
            let (elapsed,publications,results)=thread::scope(|scope|{
                let writer=scope.spawn(||{
                    start_gate.wait();let mut count=0usize;
                    while !stop.load(Ordering::Acquire){
                        published.store(Arc::clone(&fixtures[(count+1)%2]));count+=1;
                        thread::sleep(Duration::from_micros(50));
                    }count
                });
                let mut handles=Vec::new();
                for w in 0..workers{
                    let l=&ledger;let p=&published;let gate=&start_gate;
                    handles.push(scope.spawn(move||{
                        let mut stats:[Stats;8]=std::array::from_fn(|_|Stats::default());
                        gate.wait();
                        for i in 0..OPS{
                            let slot=(i+w)%8;let op=slot%2;let f=slot/2;
                            let s=&mut stats[slot];let start=Instant::now();
                            let snap=p.load_full();let g=&snap.graphs[f];let n=g.node_count();
                            let expected=&snap.expected[f][op];
                            let (result,route)=if adaptive && op==0{
                                match affected::run(g,id(0),n,l,None){
                                    Ok(o)=>{black_box(o.as_slice());let ns=start.elapsed().as_nanos() as u64;assert_eq!(o.as_slice(),expected.as_slice());(Ok(ns),match o.route{affected::Route::Inline=>0,affected::Route::Dense=>1,affected::Route::Sparse=>2})},
                                    Err(e)=>(Err(e),3)
                                }
                            }else if adaptive{
                                match impact::adaptive(g,id(0),n,l){
                                    Ok(o)=>{black_box(o.as_slice());let ns=start.elapsed().as_nanos() as u64;assert_eq!(o.as_slice(),expected.as_slice());(Ok(ns),if o.route()==impact::Route::Dense{1}else{0})},
                                    Err(e)=>(Err(e),3)
                                }
                            }else{
                                let m=if op==0{dense_bfs_memory(n,n)}else{dense_order_memory(n,n)}.unwrap();
                                match l.reserve(m.admission_bytes){
                                    Some(_lease)=>{
                                        let o=if op==0{g.affected_dense(id(0),n,m.admission_bytes)}else{g.impact_order_dense(id(0),n,m.admission_bytes)}.unwrap();
                                        black_box(&o);let ns=start.elapsed().as_nanos() as u64;assert_eq!(&o,expected);(Ok(ns),1)
                                    },None=>(Err("workspace budget"),3)
                                }
                            };
                            match result{Ok(ns)=>{s.ok.push(ns);match route{0=>s.inline+=1,1=>s.dense+=1,2=>s.fallback+=1,_=>unreachable!()}},Err(e)=>{assert_eq!(e,"workspace budget");s.denied.push(start.elapsed().as_nanos() as u64);}}
                            black_box(snap.generation);
                            assert!(l.reserved()<=l.limit());
                        }stats
                    }));
                }
                let start=Instant::now();start_gate.wait();
                let results:Vec<_>=handles.into_iter().map(|h|h.join().unwrap()).collect();
                let elapsed=start.elapsed();stop.store(true,Ordering::Release);
                (elapsed,writer.join().unwrap(),results)
            });
            assert_eq!(ledger.reserved(),0);
            let mut merged:[Stats;8]=std::array::from_fn(|_|Stats::default());
            for rows in results{for (a,b) in merged.iter_mut().zip(rows){a.ok.extend(b.ok);a.denied.extend(b.denied);a.fallback+=b.fallback;a.inline+=b.inline;a.dense+=b.dense;}}
            let mode=if adaptive{"adaptive"}else{"accounted_dense"};
            let mut success=0;let mut denied=0;let mut fallback=0;
            for (slot,s) in merged.iter_mut().enumerate(){
                let ok=s.ok.len();let fail=s.denied.len();let total=ok+fail;
                success+=ok;denied+=fail;fallback+=s.fallback;
                let p50=quantile(&mut s.ok,50);let p95=quantile(&mut s.ok,95);
                let d50=quantile(&mut s.denied,50);let d95=quantile(&mut s.denied,95);
                println!("BENCH-UEGDI-055,{workers},{budget},{mode},{},{},{total},{ok},{fail},{},{},{},{p50},{p95},{d50},{d95},{:.4},{:.4}",["Affected","ImpactOrder"][slot%2],slot/2,s.fallback,s.inline,s.dense,100.0*fail as f64/total as f64,100.0*s.fallback as f64/total as f64);
            }
            assert_eq!(success+denied,workers*OPS);
            println!("THROUGHPUT,{workers},{budget},{mode},attempts={},success={success},denied={denied},fallback={fallback},reservation_denials={},publications={publications},elapsed_ns={},attempt_ops_sec={},success_ops_sec={}",workers*OPS,ledger.denied(),elapsed.as_nanos(),(workers*OPS) as f64/elapsed.as_secs_f64(),success as f64/elapsed.as_secs_f64());
        }
    }}
}
