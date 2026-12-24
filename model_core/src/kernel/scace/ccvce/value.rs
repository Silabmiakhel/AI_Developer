//! Offline value-of-computation comparison. Never bypasses evidence validation.
#[derive(Clone,Copy,Debug)]
pub struct Action { pub gain_lower:f64, pub cost_upper:f64, pub validated:bool, pub mandatory:bool }
pub fn optional_value(a:Action, lambda:f64)->Option<f64> {
    if a.mandatory || !a.validated || !(-1.0..=1.0).contains(&a.gain_lower) || !a.cost_upper.is_finite() || a.cost_upper<0.0 || !lambda.is_finite() || lambda<0.0 {return None;}
    let v=a.gain_lower-lambda*a.cost_upper;
    if v.is_finite() {Some(v)} else {None}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn conservative_value() {
        let a=Action{gain_lower:0.2,cost_upper:2.0,validated:true,mandatory:false};
        assert!((optional_value(a,0.05).unwrap()-0.1).abs()<1e-12);
        assert!(optional_value(a,0.2).unwrap()<0.0);
        assert_eq!(optional_value(Action{mandatory:true,..a},0.05),None);
        assert_eq!(optional_value(Action{validated:false,..a},0.05),None);
        assert_eq!(optional_value(a,f64::NAN),None);
    }
}
