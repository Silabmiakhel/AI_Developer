//! Offline candidate comparison only; not an authorization to release answers.
#[derive(Clone,Copy)]
pub struct Candidate { pub cost:f64, pub risk_upper:f64, pub evidence_valid:bool, pub calibrated:bool }
pub fn cheapest_feasible(candidates:&[Candidate], max_risk:f64)->Option<usize> {
    if !(0.0..=1.0).contains(&max_risk) {return None;}
    candidates.iter().enumerate().filter(|(_,c)| c.evidence_valid && c.calibrated && c.cost.is_finite() && c.cost>=0.0 && (0.0..=max_risk).contains(&c.risk_upper))
        .min_by(|a,b| a.1.cost.total_cmp(&b.1.cost)).map(|(i,_)|i)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn constraints_before_cost() {
        let good=Candidate{cost:10.0,risk_upper:0.01,evidence_valid:true,calibrated:true};
        let c=[Candidate{cost:0.0,evidence_valid:false,..good},Candidate{cost:1.0,calibrated:false,..good},Candidate{cost:2.0,risk_upper:0.9,..good},good];
        assert_eq!(cheapest_feasible(&c,0.05),Some(3));
        assert_eq!(cheapest_feasible(&c,0.0),None);
        assert_eq!(cheapest_feasible(&c,f64::NAN),None);
    }
}
