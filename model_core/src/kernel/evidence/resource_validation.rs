//! Deterministic contention and generation retention tests.
use super::{resource_ledger::ResourceLedger,generation_accounting::AccountedGeneration};
use std::sync::{Arc,Barrier};
use arc_swap::ArcSwap;

#[test]
fn simultaneous_weighted_admission(){
    let ledger=ResourceLedger::new(100);
    let start=Barrier::new(9);
    let acquired=Barrier::new(9);
    let release=Barrier::new(9);
    std::thread::scope(|s|{
        let mut handles=Vec::new();
        for _ in 0..8{
            let (l,a,b,c)=(&ledger,&start,&acquired,&release);
            handles.push(s.spawn(move||{
                a.wait();
                let lease=l.reserve(25);
                b.wait();
                c.wait();
                lease.is_some()
            }));
        }
        start.wait();
        acquired.wait();
        let reserved=ledger.reserved();
        let denied=ledger.denied();
        release.wait();
        let successes=handles.into_iter().map(|h|usize::from(h.join().unwrap())).sum::<usize>();
        assert_eq!(successes,4);
        assert_eq!(reserved,100);
        assert_eq!(denied,4);
    });
    assert_eq!(ledger.reserved(),0);
}

#[test]
fn concurrent_readers_retain_old_generation(){
    let ledger=ResourceLedger::new(100);
    let published=ArcSwap::from(AccountedGeneration::build(&ledger,1,40,||Ok(11u64)).unwrap());
    let loaded=Barrier::new(5);
    let release=Barrier::new(5);
    std::thread::scope(|s|{
        let mut handles=Vec::new();
        for _ in 0..4{
            let (p,a,b)=(&published,&loaded,&release);
            handles.push(s.spawn(move||{
                let old=p.load_full();
                a.wait();
                b.wait();
                (old.generation(),*old.payload())
            }));
        }
        loaded.wait();
        let next=AccountedGeneration::build(&ledger,2,60,||Ok(22u64));
        let success=next.is_ok();
        if let Ok(next)=next{published.store(next);}
        let overlap=ledger.reserved();
        let denied=AccountedGeneration::<u64>::build(&ledger,3,1,||Ok(33)).is_err();
        release.wait();
        for h in handles{assert_eq!(h.join().unwrap(),(1,11));}
        assert!(success);
        assert_eq!(overlap,100);
        assert!(denied);
    });
    assert_eq!(published.load().generation(),2);
    assert_eq!(ledger.reserved(),60);
    drop(published);
    assert_eq!(ledger.reserved(),0);
}

#[test]
fn independent_sequential_accounting(){
    let ledger=ResourceLedger::new(257);
    let mut leases=Vec::new();
    let mut expected=0usize;
    let mut denied=0usize;
    let mut state=17u64;
    for _ in 0..10000{
        state=state.wrapping_mul(6364136223846793005).wrapping_add(1);
        if state%3==0 && !leases.is_empty(){
            let index=(state as usize)%leases.len();
            let (bytes,lease)=leases.swap_remove(index);
            expected-=bytes;
            drop(lease);
        }else{
            let bytes=((state>>32)%100) as usize;
            let result=ledger.reserve(bytes);
            if expected+bytes<=257{
                leases.push((bytes,result.unwrap()));
                expected+=bytes;
            }else{
                assert!(result.is_none());
                denied+=1;
            }
        }
        assert_eq!(ledger.reserved(),expected);
        assert_eq!(ledger.denied(),denied);
    }
    drop(leases);
    assert_eq!(ledger.reserved(),0);
}
