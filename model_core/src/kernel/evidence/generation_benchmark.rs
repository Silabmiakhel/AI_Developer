//! Synthetic generation lifecycle benchmark, not graph construction or concurrent reader throughput.
use super::{generation_accounting::AccountedGeneration,resource_ledger::ResourceLedger};
use arc_swap::ArcSwap;
use std::{sync::Arc,time::Instant,hint::black_box,collections::VecDeque};

struct Plain { generation:u64,payload:u64 }
const ITER:usize=20000;
const BYTES:usize=8;

fn plain(retain:usize)->u128{
    let published=ArcSwap::from_pointee(Plain{generation:0,payload:0});
    let mut readers=VecDeque::with_capacity(retain+1);
    let start=Instant::now();
    for i in 1..=ITER as u64{
        let old=published.load_full();
        let next=Arc::new(Plain{generation:i,payload:black_box(i)});
        published.store(next);
        black_box((old.generation,old.payload));
        readers.push_back(old);
        if readers.len()>retain{drop(readers.pop_front());}
    }
    drop(readers);
    drop(published);
    start.elapsed().as_nanos()
}
fn accounted(retain:usize)->u128{
    let ledger=ResourceLedger::new((retain+2)*BYTES);
    let published=ArcSwap::from(AccountedGeneration::build(&ledger,0,BYTES,||Ok(0u64)).unwrap());
    let mut readers=VecDeque::with_capacity(retain+1);
    let start=Instant::now();
    for i in 1..=ITER as u64{
        let old=published.load_full();
        let next=AccountedGeneration::build(&ledger,i,BYTES,||Ok(black_box(i))).unwrap();
        published.store(next);
        black_box((old.generation(),*old.payload()));
        readers.push_back(old);
        if readers.len()>retain{drop(readers.pop_front());}
    }
    drop(readers);
    drop(published);
    let elapsed=start.elapsed().as_nanos();
    assert_eq!(ledger.reserved(),0);
    assert_eq!(ledger.denied(),0);
    elapsed
}

#[test]
#[ignore]
fn benchmark_generation_accounting(){
    println!("GENERATION_BENCH,retained,engine,iterations,p50_batch_ns,p95_batch_ns");
    for retain in [0,1,8,64]{
        let mut times=[Vec::new(),Vec::new()];
        for round in 0..24{
            for offset in 0..2{
                let mode=(round+offset)%2;
                let elapsed=if mode==0{plain(retain)}else{accounted(retain)};
                if round>=3{times[mode].push(elapsed);}
            }
        }
        for mode in 0..2{
            times[mode].sort_unstable();
            println!("GENERATION_BENCH,{retain},{},{ITER},{},{}",["plain","accounted"][mode],times[mode][10],times[mode][19]);
        }
    }
}
