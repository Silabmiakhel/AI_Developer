use super::assessment::Recommendation;
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
static NO_EVIDENCE:AtomicU64=AtomicU64::new(0);
static STANDARD:AtomicU64=AtomicU64::new(0);
static REVIEW:AtomicU64=AtomicU64::new(0);
static RETRIEVAL_US:AtomicU64=AtomicU64::new(0);
static RETRIEVAL_MAX_US:AtomicU64=AtomicU64::new(0);
pub fn observe(r:Recommendation, retrieval_us:u64) {
    RETRIEVAL_US.fetch_add(retrieval_us,Relaxed);
    RETRIEVAL_MAX_US.fetch_max(retrieval_us,Relaxed);
    match r { Recommendation::NoEvidence=>&NO_EVIDENCE, Recommendation::Standard=>&STANDARD, Recommendation::Review=>&REVIEW }.fetch_add(1,Relaxed);
}
pub fn status_json()->String {
    format!("{{\"mode\":\"shadow\",\"no_evidence\":{},\"standard\":{},\"review\":{},\"retrieval_total_us\":{},\"retrieval_max_us\":{},\"calibrated\":false}}",NO_EVIDENCE.load(Relaxed),STANDARD.load(Relaxed),REVIEW.load(Relaxed),RETRIEVAL_US.load(Relaxed),RETRIEVAL_MAX_US.load(Relaxed))
}
