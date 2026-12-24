//! Fixed-bin calibration on independently reviewed binary outcomes.
#[derive(Clone, Copy, Debug)]
pub struct Sample { pub confidence:f64, pub correct:bool }
#[derive(Debug)]
pub struct Metrics { pub brier:f64, pub ece:f64, pub coverage:f64, pub selective_risk:Option<f64> }
pub fn evaluate(samples:&[Sample], threshold:f64)->Option<Metrics> {
    if samples.is_empty() || !(0.0..=1.0).contains(&threshold) {return None;}
    let mut bins=[(0usize,0.0f64,0usize);10];
    let (mut brier,mut accepted,mut errors)=(0.0,0usize,0usize);
    for s in samples {
        if !(0.0..=1.0).contains(&s.confidence) {return None;}
        let y=if s.correct {1.0} else {0.0};
        brier+=(s.confidence-y).powi(2);
        let b=&mut bins[((s.confidence*10.0) as usize).min(9)];
        b.0+=1; b.1+=s.confidence; b.2+=usize::from(s.correct);
        if s.confidence>=threshold {accepted+=1; errors+=usize::from(!s.correct);}
    }
    let n=samples.len() as f64;
    let ece=bins.iter().map(|(count,sum,correct)| if *count==0 {0.0} else {(*sum-*correct as f64).abs()/n}).sum();
    Some(Metrics{brier:brier/n,ece,coverage:accepted as f64/n,selective_risk:if accepted==0 {None} else {Some(errors as f64/accepted as f64)}})
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn known_metrics() {
        let m=evaluate(&[Sample{confidence:0.8,correct:true},Sample{confidence:0.8,correct:false}],0.7).unwrap();
        assert!((m.brier-0.34).abs()<1e-12);
        assert!((m.ece-0.3).abs()<1e-12);
        assert_eq!(m.coverage,1.0); assert_eq!(m.selective_risk,Some(0.5));
    }
    #[test] fn rejects_invalid_and_empty() {
        assert!(evaluate(&[],0.5).is_none());
        assert!(evaluate(&[Sample{confidence:f64::NAN,correct:true}],0.5).is_none());
        assert_eq!(evaluate(&[Sample{confidence:0.1,correct:false}],0.9).unwrap().selective_risk,None);
    }
}
