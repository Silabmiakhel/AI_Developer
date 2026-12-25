//! OPT-07.G: opt-in internal execution facade; no existing caller is rerouted.
//! Counters describe completed requests, not individual reservation attempts.
use super::{csr_storage::CsrStorage,interning::NodeId,resource_ledger::ResourceLedger,
 micro_probe_resume::{self,SelectionPolicy,ResultNodes},adaptive_impact_order::{self,Order}};
use std::sync::{Arc,atomic::{AtomicU64,Ordering}};
#[derive(Default)]
pub(super) struct ExecutionTelemetry {
    leaf_hits:AtomicU64,stack_hits:AtomicU64,dense_resumes:AtomicU64,
    sparse_fallbacks:AtomicU64,budget_denials:AtomicU64,
}
#[derive(Debug,Default,PartialEq,Eq)]
pub(super) struct TelemetrySnapshot {
    pub leaf_hits:u64,pub stack_hits:u64,pub dense_resumes:u64,
    pub sparse_fallbacks:u64,pub budget_denials:u64,
}
fn increment(c:&AtomicU64){let _=c.try_update(Ordering::Relaxed,Ordering::Relaxed,|v|Some(v.saturating_add(1)));}
impl ExecutionTelemetry {
    pub(super) const fn new() -> Self {
        Self { leaf_hits: AtomicU64::new(0), stack_hits: AtomicU64::new(0),
            dense_resumes: AtomicU64::new(0), sparse_fallbacks: AtomicU64::new(0),
            budget_denials: AtomicU64::new(0) }
    }
    // Individual counters are atomic; the combined read is not a transactional snapshot.
    pub(super) fn snapshot(&self)->TelemetrySnapshot{
        let read=|c:&AtomicU64|c.load(Ordering::Relaxed);
        TelemetrySnapshot{leaf_hits:read(&self.leaf_hits),stack_hits:read(&self.stack_hits),
            dense_resumes:read(&self.dense_resumes),sparse_fallbacks:read(&self.sparse_fallbacks),
            budget_denials:read(&self.budget_denials)}
    }
    pub(super) fn affected(&self,g:&CsrStorage,root:NodeId,limit:usize,l:&Arc<ResourceLedger>,policy:&SelectionPolicy)->Result<ResultNodes,&'static str>{
        let result=micro_probe_resume::run_policy(g,root,limit,l,None,policy);
        match &result{
            Ok(o)=>increment(match o.route{
                micro_probe_resume::Route::Inline if o.as_slice().len()==1=>&self.leaf_hits,
                micro_probe_resume::Route::Inline=>&self.stack_hits,
                micro_probe_resume::Route::Dense=>&self.dense_resumes,
                micro_probe_resume::Route::Sparse=>&self.sparse_fallbacks,
            }),
            Err("workspace budget")=>increment(&self.budget_denials),
            Err(_)=>{}
        }result
    }
    pub(super) fn impact_order(&self,g:&CsrStorage,root:NodeId,limit:usize,l:&Arc<ResourceLedger>)->Result<Order,&'static str>{
        let result=adaptive_impact_order::adaptive(g,root,limit,l);
        match &result{
            Ok(o)=>increment(match o.route(){
                adaptive_impact_order::Route::Leaf=>&self.leaf_hits,
                adaptive_impact_order::Route::Stack=>&self.stack_hits,
                adaptive_impact_order::Route::Dense=>&self.dense_resumes,
            }),
            Err("workspace budget")=>increment(&self.budget_denials),
            Err(_)=>{}
        }result
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn telemetry_regression(){
        let n=200003;let id=|i|NodeId::from_index(i).unwrap();
        let g=CsrStorage::from_rows(n,32,n*32,(0..n).map(|i|(i+1..if i<32{i+2}else{i+1}).map(id))).unwrap();
        let t=ExecutionTelemetry::default();let l=ResourceLedger::new(n*32);
        let p=SelectionPolicy::default();
        assert_eq!(t.affected(&g,id(32),33,&l,&p).unwrap().as_slice(),&[id(32)]);
        assert_eq!(t.impact_order(&g,id(31),33,&l).unwrap().as_slice(),&[id(31),id(32)]);
        assert_eq!(t.affected(&g,id(0),33,&l,&p).unwrap().as_slice().len(),33);
        let low=ResourceLedger::new(4096);
        assert_eq!(t.affected(&g,id(0),33,&low,&p).unwrap().route,micro_probe_resume::Route::Sparse);
        assert!(t.impact_order(&g,id(0),33,&low).is_err());
        assert!(t.affected(&g,id(n),33,&l,&p).is_err());
        assert_eq!(t.snapshot(),TelemetrySnapshot{leaf_hits:1,stack_hits:1,dense_resumes:1,sparse_fallbacks:1,budget_denials:1});
        assert_eq!(l.reserved(),0);assert_eq!(low.reserved(),0);
        std::thread::scope(|s|{for _ in 0..4{s.spawn(||{for _ in 0..100{t.affected(&g,id(32),33,&l,&p).unwrap();}});}});
        assert_eq!(t.snapshot().leaf_hits,401);
    }
}
