//! Lifetime accounting prototype, not a validated graph publication API.
use super::resource_ledger::{ResourceLedger,Reservation};
use std::sync::Arc;

// Payload drops before its reservation (Rust struct field drop order).
pub(super) struct AccountedGeneration<T>{
    generation:u64,
    payload:T,
    reservation:Reservation,
}
impl<T> AccountedGeneration<T>{
    // FN-UEGDI-063: reserve before invoking the fallible builder.
    // Caller supplies logical byte estimate; builder must honor it.
    pub(super) fn build(ledger:&Arc<ResourceLedger>,generation:u64,bytes:usize,
        builder:impl FnOnce()->Result<T,&'static str>)
        ->Result<Arc<Self>,&'static str>{
        let reservation=ledger.reserve(bytes).ok_or("generation budget")?;
        let payload=builder()?;
        Ok(Arc::new(Self{generation,payload,reservation}))
    }
    pub(super) fn generation(&self)->u64{self.generation}
    pub(super) fn payload(&self)->&T{&self.payload}
    pub(super) fn bytes(&self)->usize{self.reservation.bytes()}
}

#[cfg(test)]
mod tests{
    use super::*;
    use arc_swap::ArcSwap;
    #[test]
    fn retained_reader_and_build_overlap(){
        let ledger=ResourceLedger::new(100);
        let first=AccountedGeneration::build(&ledger,1,40,||Ok(10u64)).unwrap();
        let published=ArcSwap::from(first);
        let reader=published.load_full();
        let second=AccountedGeneration::build(&ledger,2,60,||{
            assert_eq!(ledger.reserved(),100);
            Ok(20u64)
        }).unwrap();
        published.store(second);
        assert_eq!(reader.generation(),1);
        assert_eq!(*reader.payload(),10);
        assert_eq!(reader.bytes(),40);
        assert_eq!(published.load().generation(),2);
        assert_eq!(ledger.reserved(),100);
        assert!(AccountedGeneration::<u64>::build(&ledger,3,1,||panic!("denied builder ran")).is_err());
        drop(reader);
        assert_eq!(ledger.reserved(),60);
        drop(published);
        assert_eq!(ledger.reserved(),0);
    }
    #[test]
    fn failed_build_releases_reservation(){
        let ledger=ResourceLedger::new(100);
        assert!(AccountedGeneration::<u64>::build(&ledger,1,80,||Err("build failed")).is_err());
        assert_eq!(ledger.reserved(),0);
        let _=std::panic::catch_unwind(||{
            let _=AccountedGeneration::<u64>::build(&ledger,1,80,||panic!("build unwind"));
        });
        assert_eq!(ledger.reserved(),0);
    }
    #[test]
    fn payload_drops_before_reservation(){
        struct Probe(Arc<ResourceLedger>);
        impl Drop for Probe{
            fn drop(&mut self){assert_eq!(self.0.reserved(),40);}
        }
        let ledger=ResourceLedger::new(100);
        let generation=AccountedGeneration::build(&ledger,1,40,||Ok(Probe(Arc::clone(&ledger)))).unwrap();
        drop(generation);
        assert_eq!(ledger.reserved(),0);
    }
}
