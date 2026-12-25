//! Shadow ranking only: empirical envelopes are not latency guarantees.
use super::{calibration_domain::CalibrationDomain,residual_calibration::ResidualEnvelope,
 execution_cost::{estimate,Engine,Coefficients,CostInterval},execution_selector::Selection,
 graph_features::{GraphFeatures,Operation}};

pub(super) struct Profile {
    engine:Engine,
    coefficients:Coefficients,
    domain:CalibrationDomain,
    residual:ResidualEnvelope,
}
impl Profile {
    pub(super) fn fit(engine:Engine,coefficients:Coefficients,rows:&[(GraphFeatures,u64)])->Result<Self,&'static str>{
        let first=rows.first().ok_or("missing calibration")?;
        let mut domain=CalibrationDomain::new(&first.0)?;
        let mut residual=ResidualEnvelope::default();
        for (f,ns) in rows{
            domain.observe(f)?;
            residual.observe(&estimate(f,engine,coefficients)?,*ns)?;
        }
        Ok(Self{engine,coefficients,domain,residual})
    }
}
#[derive(Clone,Copy)]
pub(super) struct CalibratedCandidate<'a>{
    pub engine:Engine,
    pub eligible:bool,
    pub profile:Option<&'a Profile>,
}

// FN-UEGDI-071: no allocations, no traversal, no implicit fallback.
pub(super) fn select_calibrated(f:&GraphFeatures,candidates:&[CalibratedCandidate<'_>;3])->Result<Selection,&'static str>{
    if f.nodes==0 || f.visit_cap==0 || f.visit_cap>f.nodes ||
        f.root_degree>=f.nodes || f.root_degree>f.edges{return Err("invalid features");}
    if f.root_degree>=f.visit_cap{return Err("visit limit");}
    for (i,c) in candidates.iter().enumerate(){
        if candidates[..i].iter().any(|p|p.engine==c.engine){return Err("duplicate engine");}
        if c.profile.is_some_and(|p|p.engine!=c.engine){return Err("profile engine mismatch");}
    }
    let mut scores:[Option<CostInterval>;3]=[None,None,None];
    for (i,c) in candidates.iter().enumerate(){
        if !c.eligible || (c.engine==Engine::Sparse && f.operation==Operation::ImpactOrder){continue;}
        let Some(p)=c.profile else{return Ok(Selection::Uncertain)};
        if !p.domain.contains(f)?{return Ok(Selection::Uncertain);}
        scores[i]=Some(p.residual.adjust(&estimate(f,c.engine,p.coefficients)?)?);
    }
    for (i,s) in scores.iter().enumerate(){
        if let Some(s)=s{
            if scores.iter().enumerate().all(|(j,o)|i==j || o.as_ref().map_or(true,|o|s.high_ns<o.low_ns)){
                return Ok(Selection::Preferred(candidates[i].engine));
            }
        }
    }
    Ok(if scores.iter().all(Option::is_none){Selection::NoEligible}else{Selection::Uncertain})
}
#[cfg(test)]
mod tests{
    use super::*;
    fn f()->GraphFeatures{GraphFeatures{nodes:100,edges:99,root_degree:1,visit_cap:100,operation:Operation::Affected}}
    fn p(engine:Engine,base:u64,ns:u64)->Profile{
        Profile::fit(engine,Coefficients{base_ns:base,per_graph_node_ns:0,per_visited_node_ns:0,per_scanned_edge_ns:0},&[(f(),ns)]).unwrap()
    }
    fn c(p:&Profile)->CalibratedCandidate<'_>{CalibratedCandidate{engine:p.engine,eligible:true,profile:Some(p)}}
    #[test]
    fn widened_intervals_and_permutation(){
        let a=p(Engine::Mutable,100,100);
        let b=p(Engine::Sparse,200,200);
        let d=p(Engine::Dense,10,20);
        assert_eq!(select_calibrated(&f(),&[c(&a),c(&b),c(&d)]),Ok(Selection::Preferred(Engine::Dense)));
        assert_eq!(select_calibrated(&f(),&[c(&d),c(&a),c(&b)]),Ok(Selection::Preferred(Engine::Dense)));
        let d=p(Engine::Dense,10,100);
        assert_eq!(select_calibrated(&f(),&[c(&a),c(&b),c(&d)]),Ok(Selection::Uncertain));
    }
    #[test]
    fn missing_domain_and_identity(){
        let a=p(Engine::Mutable,100,100);let b=p(Engine::Sparse,200,200);let d=p(Engine::Dense,10,10);
        let mut x=f();x.nodes=101;
        let mut cs=[c(&a),c(&b),c(&d)];
        assert_eq!(select_calibrated(&x,&cs),Ok(Selection::Uncertain));
        cs[2].profile=None;
        assert_eq!(select_calibrated(&f(),&cs),Ok(Selection::Uncertain));
        cs[2].profile=Some(&a);
        assert_eq!(select_calibrated(&f(),&cs),Err("profile engine mismatch"));
        cs[2]=c(&d);
        for v in &mut cs{v.eligible=false;}
        assert_eq!(select_calibrated(&f(),&cs),Ok(Selection::NoEligible));
    }
}
