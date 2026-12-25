//! Experimental admission for dense workspace only. No execution or freshness proof.
use std::sync::Arc;
use super::{execution_cost::Engine,execution_selector::{select,Candidate,Selection},graph_features::{GraphFeatures,Operation},resource_ledger::{ResourceLedger,Reservation},workspace_accounting::{dense_bfs_memory,dense_order_memory}};

pub(super) enum Admission {
    Reserved(Reservation),
    Uncertain,
    NoEligible,
    BudgetDenied,
}

// FN-UEGDI-067: unknown workspace bounds are ineligible, not zero.
// Caller eligibility is experimental; reservation covers logical dense workspace only.
pub(super) fn admit(f:&GraphFeatures,mut candidates:[Candidate;3],ledger:&Arc<ResourceLedger>)->Result<Admission,&'static str>{
    for c in &mut candidates {
        if c.engine!=Engine::Dense { c.eligible=false; }
    }
    match select(f,&candidates)? {
        Selection::Uncertain=>Ok(Admission::Uncertain),
        Selection::NoEligible=>Ok(Admission::NoEligible),
        Selection::Preferred(Engine::Dense)=>{
            let m=match f.operation {
                Operation::Affected=>dense_bfs_memory(f.nodes,f.visit_cap)?,
                Operation::ImpactOrder=>dense_order_memory(f.nodes,f.visit_cap)?,
            };
            Ok(match ledger.reserve(m.admission_bytes){
                Some(lease)=>Admission::Reserved(lease),
                None=>Admission::BudgetDenied,
            })
        }
        Selection::Preferred(_)=>Err("unsupported admission"),
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    use super::super::execution_cost::Coefficients;
    fn candidates()->[Candidate;3]{
        [Engine::Mutable,Engine::Sparse,Engine::Dense].map(|engine|Candidate{
            engine,eligible:true,coefficients:Some(Coefficients{base_ns:1,per_graph_node_ns:0,per_visited_node_ns:0,per_scanned_edge_ns:0})
        })
    }
    fn features(operation:Operation)->GraphFeatures{
        GraphFeatures{nodes:65,edges:64,root_degree:1,visit_cap:65,operation}
    }
    #[test]
    fn exact_budget_and_live_reservation(){
        for op in [Operation::Affected,Operation::ImpactOrder]{
            let f=features(op);
            let bytes=match op{Operation::Affected=>dense_bfs_memory(65,65),Operation::ImpactOrder=>dense_order_memory(65,65)}.unwrap().admission_bytes;
            let ledger=ResourceLedger::new(bytes);
            let Admission::Reserved(lease)=admit(&f,candidates(),&ledger).unwrap() else{panic!("expected lease")};
            assert_eq!(lease.bytes(),bytes);
            assert!(matches!(admit(&f,candidates(),&ledger).unwrap(),Admission::BudgetDenied));
            drop(lease);
            assert_eq!(ledger.reserved(),0);
            assert!(matches!(admit(&f,candidates(),&ledger).unwrap(),Admission::Reserved(_)));
            assert_eq!(ledger.reserved(),0);
            assert!(matches!(admit(&f,candidates(),&ResourceLedger::new(bytes-1)).unwrap(),Admission::BudgetDenied));
        }
    }
    #[test]
    fn unknown_bounds_and_calibration_fail_closed(){
        let f=features(Operation::Affected);
        let ledger=ResourceLedger::new(usize::MAX);
        let mut c=candidates();
        c[2].eligible=false;
        assert!(matches!(admit(&f,c,&ledger).unwrap(),Admission::NoEligible));
        c[2].eligible=true;c[2].coefficients=None;
        assert!(matches!(admit(&f,c,&ledger).unwrap(),Admission::Uncertain));
        assert_eq!(ledger.reserved(),0);
    }
}
