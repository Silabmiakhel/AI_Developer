//! Experimental marginal range guard, not proof of in-distribution topology.
use super::graph_features::{GraphFeatures,Operation};

pub(super) struct CalibrationDomain {
    operation:Operation,
    min:[usize;4],
    max:[usize;4],
}
fn features(f:&GraphFeatures)->Result<[usize;4],&'static str>{
    if f.nodes==0 || f.visit_cap==0 || f.visit_cap>f.nodes ||
        f.root_degree>=f.nodes || f.root_degree>f.edges || f.root_degree>=f.visit_cap {
        return Err("invalid features");
    }
    Ok([f.nodes,f.edges,f.root_degree,f.visit_cap])
}
impl CalibrationDomain {
    // FN-UEGDI-070: fit only on training features, separately per operation.
    pub(super) fn new(f:&GraphFeatures)->Result<Self,&'static str>{
        let x=features(f)?;
        Ok(Self{operation:f.operation,min:x,max:x})
    }
    pub(super) fn observe(&mut self,f:&GraphFeatures)->Result<(),&'static str>{
        if f.operation!=self.operation{return Err("operation mismatch");}
        let x=features(f)?;
        for i in 0..4{
            self.min[i]=self.min[i].min(x[i]);
            self.max[i]=self.max[i].max(x[i]);
        }
        Ok(())
    }
    pub(super) fn contains(&self,f:&GraphFeatures)->Result<bool,&'static str>{
        let x=features(f)?;
        Ok(f.operation==self.operation && (0..4).all(|i|self.min[i]<=x[i] && x[i]<=self.max[i]))
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn f(n:usize)->GraphFeatures{
        GraphFeatures{nodes:n,edges:n-1,root_degree:1,visit_cap:n,operation:Operation::Affected}
    }
    #[test]
    fn range_and_operation(){
        let mut d=CalibrationDomain::new(&f(10)).unwrap();
        d.observe(&f(100)).unwrap();
        assert!(d.contains(&f(10)).unwrap());
        assert!(d.contains(&f(50)).unwrap());
        assert!(d.contains(&f(100)).unwrap());
        assert!(!d.contains(&f(101)).unwrap());
        let mut x=f(50);x.operation=Operation::ImpactOrder;
        assert!(!d.contains(&x).unwrap());
        assert!(d.observe(&x).is_err());
    }
    #[test]
    fn invalid_and_unseen_degree(){
        let mut d=CalibrationDomain::new(&f(10)).unwrap();
        let mut x=f(10);x.root_degree=2;
        assert!(!d.contains(&x).unwrap());
        x.visit_cap=0;
        assert!(d.observe(&x).is_err());
        assert!(d.contains(&x).is_err());
        assert!(d.contains(&f(10)).unwrap());
    }
}
