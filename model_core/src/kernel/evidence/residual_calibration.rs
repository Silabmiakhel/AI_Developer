//! Experimental empirical envelope; no statistical coverage guarantee.
use super::execution_cost::CostInterval;

#[derive(Debug,Default,PartialEq,Eq)]
pub(super) struct ResidualEnvelope {
    below:u64,
    above:u64,
    samples:usize,
}

impl ResidualEnvelope {
    // FN-UEGDI-068: maximum observed violations of structural score intervals.
    // Fit on calibration data only; do not update on held-out evaluation.
    pub(super) fn observe(&mut self,score:&CostInterval,observed_ns:u64)->Result<(),&'static str>{
        if score.low_ns>score.high_ns || observed_ns==0{return Err("invalid observation");}
        let count=self.samples.checked_add(1).ok_or("sample overflow")?;
        self.below=self.below.max(score.low_ns.saturating_sub(observed_ns));
        self.above=self.above.max(observed_ns.saturating_sub(score.high_ns));
        self.samples=count;
        Ok(())
    }

    // FN-UEGDI-069: widen the structural interval, never narrow it.
    pub(super) fn adjust(&self,score:&CostInterval)->Result<CostInterval,&'static str>{
        if self.samples==0{return Err("missing calibration");}
        if score.low_ns>score.high_ns{return Err("invalid interval");}
        Ok(CostInterval{
            low_ns:score.low_ns.saturating_sub(self.below),
            high_ns:score.high_ns.checked_add(self.above).ok_or("cost overflow")?,
        })
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn asymmetric_envelope_and_order_independence(){
        let score=CostInterval{low_ns:100,high_ns:200};
        for observations in [[70,250,150],[250,150,70]]{
            let mut e=ResidualEnvelope::default();
            for ns in observations{e.observe(&score,ns).unwrap();}
            assert_eq!(e.adjust(&score),Ok(CostInterval{low_ns:70,high_ns:250}));
            assert_eq!(e.adjust(&CostInterval{low_ns:10,high_ns:20}),Ok(CostInterval{low_ns:0,high_ns:70}));
        }
    }
    #[test]
    fn invalid_missing_and_overflow(){
        let mut e=ResidualEnvelope::default();
        let score=CostInterval{low_ns:100,high_ns:200};
        assert_eq!(e.adjust(&score),Err("missing calibration"));
        assert!(e.observe(&score,0).is_err());
        assert!(e.observe(&CostInterval{low_ns:2,high_ns:1},1).is_err());
        assert_eq!(e.samples,0);
        e.observe(&score,201).unwrap();
        assert_eq!(e.adjust(&CostInterval{low_ns:0,high_ns:u64::MAX}),Err("cost overflow"));
    }
}
