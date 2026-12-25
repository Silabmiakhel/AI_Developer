//! Experimental accounting of admitted bytes, not a process RAM cap.
use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

pub(super) struct ResourceLedger {
    limit:usize,
    reserved:AtomicUsize,
    denied:AtomicUsize,
}

// FN-UEGDI-062: non-cloneable owned reservation; ledger outlives every lease.
pub(super) struct Reservation {
    ledger:Arc<ResourceLedger>,
    bytes:usize,
}

impl ResourceLedger {
    pub(super) fn new(limit:usize)->Arc<Self>{
        Arc::new(Self{limit,reserved:AtomicUsize::new(0),denied:AtomicUsize::new(0)})
    }

    // FN-UEGDI-061: linearizable weighted admission with overflow rejection.
    pub(super) fn reserve(self:&Arc<Self>,bytes:usize)->Option<Reservation>{
        if self.reserved.try_update(Ordering::AcqRel,Ordering::Acquire,|current|
            current.checked_add(bytes).filter(|&next|next<=self.limit)).is_err(){
            let _=self.denied.try_update(Ordering::Relaxed,Ordering::Relaxed,|n|Some(n.saturating_add(1)));
            return None;
        }
        Some(Reservation{ledger:Arc::clone(self),bytes})
    }

    pub(super) fn reserved(&self)->usize{self.reserved.load(Ordering::Acquire)}
    pub(super) fn denied(&self)->usize{self.denied.load(Ordering::Relaxed)}
    pub(super) fn limit(&self)->usize{self.limit}
}

impl Reservation {
    pub(super) fn bytes(&self)->usize{self.bytes}
}

impl Drop for Reservation {
    fn drop(&mut self){
        self.ledger.reserved.fetch_sub(self.bytes,Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn weighted_bound_and_release(){
        let l=ResourceLedger::new(100);
        let a=l.reserve(60).unwrap();
        let b=l.reserve(40).unwrap();
        assert_eq!(a.bytes(),60);
        assert_eq!(l.limit(),100);
        assert_eq!(l.reserved(),100);
        assert!(l.reserve(1).is_none());
        assert_eq!(l.denied(),1);
        drop(a);
        assert_eq!(l.reserved(),40);
        assert!(l.reserve(60).is_some());
        drop(b);
        assert_eq!(l.reserved(),0);
    }
    #[test]
    fn overflow_zero_and_unwind(){
        let l=ResourceLedger::new(usize::MAX);
        let a=l.reserve(usize::MAX).unwrap();
        assert!(l.reserve(1).is_none());
        assert!(l.reserve(0).is_some());
        drop(a);
        let _=std::panic::catch_unwind(||{
            let _lease=l.reserve(17).unwrap();
            panic!("test unwind");
        });
        assert_eq!(l.reserved(),0);
        let zero=ResourceLedger::new(0);
        assert!(zero.reserve(1).is_none());
        assert!(zero.reserve(0).is_some());
    }
    #[test]
    fn owned_lease_retains_ledger(){
        let l=ResourceLedger::new(10);
        let weak=Arc::downgrade(&l);
        let lease=l.reserve(10).unwrap();
        drop(l);
        assert!(weak.upgrade().is_some());
        drop(lease);
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn concurrent_weighted_bound(){
        let l=ResourceLedger::new(100);
        std::thread::scope(|s|{
            for i in 1..=8{
                let l=Arc::clone(&l);
                s.spawn(move||{
                    for _ in 0..1000{
                        if let Some(_lease)=l.reserve(i*7){
                            assert!(l.reserved()<=100);
                            std::thread::yield_now();
                        }
                    }
                });
            }
        });
        assert_eq!(l.reserved(),0);
    }
}
