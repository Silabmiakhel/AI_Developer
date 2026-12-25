mod contracts;
mod planner;
mod task_analyzer;
mod scace;
pub mod scheduler;
pub mod residency;
pub mod context;
pub mod evidence;
pub use contracts::{RequestPolicy,Route};
use std::sync::atomic::{AtomicU64,Ordering};
static ANALYZED:AtomicU64=AtomicU64::new(0);
static COMPLEX_SIGNALS:AtomicU64=AtomicU64::new(0);
pub fn observe_task(text:&str) -> bool {
    let profile=task_analyzer::analyze(text);
    ANALYZED.fetch_add(1,Ordering::Relaxed);
    if profile.complex_signal { COMPLEX_SIGNALS.fetch_add(1,Ordering::Relaxed); }
    profile.complex_signal
}
pub fn observe_evidence(sources:usize, bytes:usize, structural:bool, elapsed_us:u64) {
    scace::observe(scace::assess(sources,bytes,structural),elapsed_us);
}
static REJECTED:AtomicU64=AtomicU64::new(0);
static GROUNDED:AtomicU64=AtomicU64::new(0);
static CANDIDATE:AtomicU64=AtomicU64::new(0);
pub fn select(policy:RequestPolicy)->Route {
    let route=planner::plan(policy);
    match route { Route::Reject=>&REJECTED,Route::Grounded=>&GROUNDED,Route::ReviewedCandidate=>&CANDIDATE }.fetch_add(1,Ordering::Relaxed);
    route
}
pub fn status_json()->String {
    format!("{{\"ok\":true,\"policy_version\":1,\"rejected\":{},\"grounded\":{},\"candidate\":{},\"analyzed\":{},\"complex_signals\":{},\"semantic_classifier_ready\":false,\"adaptive_cost_ready\":false,\"scace\":{},\"scheduler\":{},\"residency\":{},\"context\":{},\"evidence\":{}}}",REJECTED.load(Ordering::Relaxed),GROUNDED.load(Ordering::Relaxed),CANDIDATE.load(Ordering::Relaxed),ANALYZED.load(Ordering::Relaxed),COMPLEX_SIGNALS.load(Ordering::Relaxed),scace::status_json(),scheduler::status_json(),residency::status_json(),context::status_json(),evidence::status_json())
}
