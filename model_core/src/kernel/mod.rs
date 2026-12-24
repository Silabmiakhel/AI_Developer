mod contracts;
mod planner;
pub use contracts::{RequestPolicy,Route};
use std::sync::atomic::{AtomicU64,Ordering};
static REJECTED:AtomicU64=AtomicU64::new(0);
static GROUNDED:AtomicU64=AtomicU64::new(0);
static CANDIDATE:AtomicU64=AtomicU64::new(0);
pub fn select(policy:RequestPolicy)->Route {
    let route=planner::plan(policy);
    match route { Route::Reject=>&REJECTED,Route::Grounded=>&GROUNDED,Route::ReviewedCandidate=>&CANDIDATE }.fetch_add(1,Ordering::Relaxed);
    route
}
pub fn status_json()->String {
    format!("{{\"ok\":true,\"policy_version\":1,\"rejected\":{},\"grounded\":{},\"candidate\":{},\"adaptive_cost_ready\":false}}",REJECTED.load(Ordering::Relaxed),GROUNDED.load(Ordering::Relaxed),CANDIDATE.load(Ordering::Relaxed))
}
