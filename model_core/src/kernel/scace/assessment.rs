#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recommendation { NoEvidence, Standard, Review }
#[derive(Clone, Copy, Debug)]
pub struct EvidenceProfile {
    pub nonempty_sources: usize,
    pub context_bytes: usize,
    pub structural_signal: bool,
}
pub fn assess(nonempty_sources:usize, context_bytes:usize, structural_signal:bool)->Recommendation {
    let p=EvidenceProfile{nonempty_sources,context_bytes,structural_signal};
    if p.nonempty_sources==0 || p.context_bytes==0 { Recommendation::NoEvidence }
    else if p.structural_signal || p.nonempty_sources==1 { Recommendation::Review }
    else { Recommendation::Standard }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn missing_evidence_dominates() {
        for signal in [false,true] {
            assert_eq!(assess(0,100,signal),Recommendation::NoEvidence);
            assert_eq!(assess(2,0,signal),Recommendation::NoEvidence);
        }
    }
    #[test] fn conservative_review() {
        assert_eq!(assess(1,100,false),Recommendation::Review);
        assert_eq!(assess(3,100,true),Recommendation::Review);
        assert_eq!(assess(3,100,false),Recommendation::Standard);
    }
}
