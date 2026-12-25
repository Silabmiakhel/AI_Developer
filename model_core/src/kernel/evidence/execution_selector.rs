//! Experimental ranking only. Eligibility inputs are not runtime admission proofs.
use super::{execution_cost::{estimate,Engine,Coefficients,CostInterval},graph_features::{GraphFeatures,Operation}};

#[derive(Clone,Copy)]
pub(super) struct Candidate {
    pub engine:Engine,
    pub eligible:bool,
    pub coefficients:Option<Coefficients>,
}
#[derive(Debug,PartialEq,Eq)]
pub(super) enum Selection { Preferred(Engine), Uncertain, NoEligible }

// FN-UEGDI-066: select only strict interval dominance; ties abstain.
// Missing calibration on any eligible compatible candidate prevents ranking.
pub(super) fn select(f:&GraphFeatures,candidates:&[Candidate;3])->Result<Selection,&'static str>{
    if f.nodes==0 || f.visit_cap==0 || f.visit_cap>f.nodes ||
        f.root_degree>=f.nodes || f.root_degree>f.edges {
        return Err("invalid features");
    }
    if f.root_degree>=f.visit_cap{return Err("visit limit");}
    for (i,c) in candidates.iter().enumerate(){
        if candidates[..i].iter().any(|other|other.engine==c.engine){
            return Err("duplicate engine");
        }
    }
    let mut scores:[Option<CostInterval>;3]=[None,None,None];
    let mut missing=false;
    for (i,c) in candidates.iter().enumerate(){
        if !c.eligible || (c.engine==Engine::Sparse && f.operation==Operation::ImpactOrder){continue;}
        match c.coefficients{
            Some(coeff)=>scores[i]=Some(estimate(f,c.engine,coeff)?),
            None=>missing=true,
        }
    }
    if missing{return Ok(Selection::Uncertain);}
    for (i,score) in scores.iter().enumerate(){
        if let Some(score)=score{
            if scores.iter().enumerate().all(|(j,other)|i==j || other.as_ref().map_or(true,|v|score.high_ns<v.low_ns)){
                return Ok(Selection::Preferred(candidates[i].engine));
            }
        }
    }
    Ok(if scores.iter().all(Option::is_none){Selection::NoEligible}else{Selection::Uncertain})
}

#[cfg(test)]
mod tests{
    use super::*;
    fn features()->GraphFeatures{GraphFeatures{nodes:100,edges:99,root_degree:1,visit_cap:100,operation:Operation::Affected}}
    fn candidate(engine:Engine,base:u64)->Candidate{
        Candidate{engine,eligible:true,coefficients:Some(Coefficients{base_ns:base,per_graph_node_ns:0,per_visited_node_ns:0,per_scanned_edge_ns:0})}
    }
    #[test]
    fn strict_dominance_and_permutation(){
        let a=candidate(Engine::Mutable,20);
        let b=candidate(Engine::Sparse,10);
        let c=candidate(Engine::Dense,30);
        for order in [[a,b,c],[c,a,b],[b,c,a]]{
            assert_eq!(select(&features(),&order),Ok(Selection::Preferred(Engine::Sparse)));
        }
        assert_eq!(select(&features(),&[a,a,c]),Err("duplicate engine"));
    }
    #[test]
    fn uncertainty_and_eligibility(){
        let mut a=candidate(Engine::Mutable,10);
        let mut b=candidate(Engine::Sparse,10);
        let mut c=candidate(Engine::Dense,30);
        let mut f=features();
        assert_eq!(select(&f,&[a,b,c]),Ok(Selection::Uncertain));
        b.coefficients=None;
        assert_eq!(select(&f,&[a,b,c]),Ok(Selection::Uncertain));
        f.operation=Operation::ImpactOrder;
        assert_eq!(select(&f,&[a,b,c]),Ok(Selection::Preferred(Engine::Mutable)));
        a.eligible=false;c.eligible=false;
        assert_eq!(select(&f,&[a,b,c]),Ok(Selection::NoEligible));
        f.visit_cap=1;
        assert_eq!(select(&f,&[a,b,c]),Err("visit limit"));
    }
    #[test]
    fn overlapping_intervals_abstain(){
        let mut a=candidate(Engine::Mutable,0);
        a.coefficients.as_mut().unwrap().per_visited_node_ns=1;
        let b=candidate(Engine::Sparse,50);
        let c=candidate(Engine::Dense,200);
        assert_eq!(select(&features(),&[a,b,c]),Ok(Selection::Uncertain));
    }
}
