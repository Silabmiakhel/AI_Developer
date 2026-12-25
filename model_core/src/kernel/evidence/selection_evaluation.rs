//! Experimental evaluation of matched measurements, not runtime admission.
use super::{execution_cost::Engine,execution_selector::Selection,graph_features::{GraphFeatures,Operation}};

#[derive(Clone,Copy)]
pub(super) struct Measurement {
    pub engine:Engine,
    pub eligible:bool,
    pub p50_ns:Option<u64>,
}
#[derive(Debug,PartialEq,Eq)]
pub(super) enum Outcome {
    Selected{best_ns:u64,selected_ns:u64,regret_ns:u64},
    Uncertain,
    NoEligible,
}
// FN-UEGDI-072: require complete positive measurements for eligible alternatives.
// Eligibility and matched benchmark conditions must be established by the caller.
pub(super) fn evaluate(f:&GraphFeatures,selection:Selection,rows:&[Measurement;3])->Result<Outcome,&'static str>{
    f.validate()?;
    let mut best=None::<u64>;
    let mut chosen=None::<u64>;
    for (i,r) in rows.iter().enumerate(){
        if rows[..i].iter().any(|p|p.engine==r.engine){return Err("duplicate engine");}
        if !r.eligible{continue;}
        if r.engine==Engine::Sparse && f.operation==Operation::ImpactOrder{return Err("incompatible eligibility");}
        let ns=r.p50_ns.filter(|n|*n>0).ok_or("missing or zero measurement")?;
        best=Some(best.map_or(ns,|b|b.min(ns)));
        if matches!(&selection,Selection::Preferred(e) if *e==r.engine){chosen=Some(ns);}
    }
    match (selection,best,chosen){
        (Selection::Preferred(_),Some(best_ns),Some(selected_ns))=>Ok(Outcome::Selected{best_ns,selected_ns,regret_ns:selected_ns-best_ns}),
        (Selection::Uncertain,Some(_),_)=>Ok(Outcome::Uncertain),
        (Selection::NoEligible,None,_)=>Ok(Outcome::NoEligible),
        _=>Err("selection eligibility mismatch"),
    }
}

#[derive(Debug,Default,PartialEq,Eq)]
pub(super) struct Evaluation {
    pub selected:u64,
    pub uncertain:u64,
    pub no_eligible:u64,
    pub regret_sum_ns:u128,
    pub max_regret_ns:u64,
    pub optimal:u64,
}
impl Evaluation {
    pub(super) fn observe(&mut self,outcome:Outcome)->Result<(),&'static str>{
        let total=self.selected.checked_add(self.uncertain).and_then(|v|v.checked_add(self.no_eligible)).ok_or("count overflow")?;
        total.checked_add(1).ok_or("count overflow")?;
        match outcome{
            Outcome::Selected{best_ns,selected_ns,regret_ns}=>{
                if best_ns==0 || selected_ns.checked_sub(best_ns)!=Some(regret_ns){return Err("invalid outcome");}
                let sum=self.regret_sum_ns.checked_add(u128::from(regret_ns)).ok_or("regret overflow")?;
                self.selected+=1;
                self.regret_sum_ns=sum;
                self.max_regret_ns=self.max_regret_ns.max(regret_ns);
                if regret_ns==0{self.optimal+=1;}
            }
            Outcome::Uncertain=>self.uncertain+=1,
            Outcome::NoEligible=>self.no_eligible+=1,
        }
        Ok(())
    }
    // Exact numerator/denominator; no eligible requests means undefined coverage.
    pub(super) fn coverage(&self)->Option<(u64,u64)>{
        let n=self.selected.checked_add(self.uncertain)?;
        (n>0).then_some((self.selected,n))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn f()->GraphFeatures{GraphFeatures{nodes:10,edges:9,root_degree:1,visit_cap:10,operation:Operation::Affected}}
    fn rows()->[Measurement;3]{
        [Engine::Mutable,Engine::Sparse,Engine::Dense].map(|engine|Measurement{engine,eligible:true,p50_ns:Some(match engine{Engine::Mutable=>100,Engine::Sparse=>80,Engine::Dense=>20})})
    }
    #[test]
    fn regret_and_coverage(){
        let r=rows();let mut e=Evaluation::default();
        assert_eq!(e.coverage(),None);
        let o=evaluate(&f(),Selection::Preferred(Engine::Mutable),&r).unwrap();
        assert_eq!(o,Outcome::Selected{best_ns:20,selected_ns:100,regret_ns:80});
        e.observe(o).unwrap();
        e.observe(evaluate(&f(),Selection::Preferred(Engine::Dense),&r).unwrap()).unwrap();
        e.observe(evaluate(&f(),Selection::Uncertain,&r).unwrap()).unwrap();
        let mut r=r;for v in &mut r{v.eligible=false;}
        e.observe(evaluate(&f(),Selection::NoEligible,&r).unwrap()).unwrap();
        assert_eq!(e.coverage(),Some((2,3)));
        assert_eq!((e.regret_sum_ns,e.max_regret_ns,e.optimal,e.no_eligible),(80,80,1,1));
    }
    #[test]
    fn rejects_missing_incompatible_and_inconsistent(){
        let mut r=rows();
        assert!(evaluate(&f(),Selection::NoEligible,&r).is_err());
        r[2].p50_ns=None;
        assert!(evaluate(&f(),Selection::Preferred(Engine::Mutable),&r).is_err());
        r[2].eligible=false;
        assert!(evaluate(&f(),Selection::Preferred(Engine::Dense),&r).is_err());
        let mut x=f();x.operation=Operation::ImpactOrder;
        assert!(evaluate(&x,Selection::Uncertain,&r).is_err());
        r[1].eligible=false;
        assert_eq!(evaluate(&x,Selection::Preferred(Engine::Mutable),&r),Ok(Outcome::Selected{best_ns:100,selected_ns:100,regret_ns:0}));
        let mut e=Evaluation::default();
        assert!(e.observe(Outcome::Selected{best_ns:10,selected_ns:5,regret_ns:0}).is_err());
        assert_eq!(e,Evaluation::default());
    }
}
