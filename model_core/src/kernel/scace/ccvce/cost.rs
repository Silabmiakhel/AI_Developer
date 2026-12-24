//! Fixed-size latency histogram; no allocation on observation.
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
const BOUNDS:[u64;9]=[100,500,1000,5000,10000,50000,100000,500000,1000000];
static BINS:[AtomicU64;10]=[const {AtomicU64::new(0)};10];
fn bucket(us:u64)->usize { BOUNDS.partition_point(|&b| b<us) }
pub fn observe(us:u64) { BINS[bucket(us)].fetch_add(1,Relaxed); }
pub fn status_json()->String {
    let counts:Vec<String>=BINS.iter().map(|b|b.load(Relaxed).to_string()).collect();
    format!("{{\"mode\":\"shadow\",\"bounds_us\":[100,500,1000,5000,10000,50000,100000,500000,1000000],\"counts\":[{}],\"utility_calibrated\":false,\"budget_control\":false}}",counts.join(","))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn boundaries() { assert_eq!(bucket(0),0); assert_eq!(bucket(100),0); assert_eq!(bucket(101),1); assert_eq!(bucket(1000000),8); assert_eq!(bucket(u64::MAX),9); }
}
