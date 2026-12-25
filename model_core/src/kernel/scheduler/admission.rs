use std::sync::atomic::{AtomicUsize,AtomicU64,Ordering};
/// Current Unix time in seconds; 0 only if the system clock is unavailable (fail-closed callers treat 0 as "no data").
pub fn unix_now_secs()->u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d|d.as_secs()).unwrap_or(0)
}
pub struct Admission {
    limit:usize,
    active:AtomicUsize,
    rejected:AtomicU64,
    /// Unix seconds of the last permit grant or release; input for the evolution idle gate.
    last_activity:AtomicU64,
}
pub struct Permit<'a>(&'a Admission);
impl Admission {
    pub const fn new(limit:usize)->Self { Self{limit,active:AtomicUsize::new(0),rejected:AtomicU64::new(0),last_activity:AtomicU64::new(0)} }
    pub fn try_enter(&self)->Option<Permit<'_>> {
        let now=unix_now_secs();
        if self.active.try_update(Ordering::AcqRel,Ordering::Acquire,|n| if n<self.limit {Some(n+1)} else {None}).is_ok() {self.touch_at(now);Some(Permit(self))}
        else {self.rejected.fetch_add(1,Ordering::Relaxed);None}
    }
    /// Number of permits currently held (idle-gate input: must be 0 to start training).
    pub fn active(&self)->u64 { self.active.load(Ordering::Acquire) as u64 }
    pub fn touch_at(&self,now:u64) { self.last_activity.store(now,Ordering::Release); }
    pub fn last_activity(&self)->u64 { self.last_activity.load(Ordering::Acquire) }
    /// Seconds since last activity at instant `now` (explicit clock for deterministic tests).
    pub fn idle_secs_at(&self,now:u64)->u64 { now.saturating_sub(self.last_activity.load(Ordering::Acquire)) }
    pub fn status_json(&self)->String {
        let now=unix_now_secs();
        format!("{{\"limit\":{},\"active\":{},\"rejected\":{},\"queue\":false,\"last_activity_unix\":{},\"idle_secs\":{}}}",self.limit,self.active.load(Ordering::Acquire),self.rejected.load(Ordering::Relaxed),self.last_activity(),self.idle_secs_at(now))
    }
}
impl Drop for Permit<'_> { fn drop(&mut self) {self.0.active.fetch_sub(1,Ordering::AcqRel);self.0.touch_at(unix_now_secs());} }
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn capacity_and_release() {
        let a=Admission::new(2);let p=a.try_enter().unwrap();let q=a.try_enter().unwrap();
        assert!(a.try_enter().is_none());drop(p);assert!(a.try_enter().is_some());drop(q);
        assert_eq!(a.active.load(Ordering::Acquire),0);
    }
    #[test] fn panic_releases() {
        let a=Admission::new(1);
        let _=std::panic::catch_unwind(||{let _p=a.try_enter().unwrap();panic!("test");});
        assert!(a.try_enter().is_some());
    }
    #[test] fn active_and_idle_inputs() {
        let a=Admission::new(1);
        assert_eq!(a.active(),0);
        a.touch_at(1000);assert_eq!(a.idle_secs_at(1900),900);assert_eq!(a.idle_secs_at(500),0);
        let p=a.try_enter().unwrap();assert_eq!(a.active(),1);
        drop(p);assert_eq!(a.active(),0);
    }
    #[test] fn concurrent_bound() {
        let a=Admission::new(2);
        std::thread::scope(|s| {for _ in 0..8 {let a=&a;s.spawn(move||{for _ in 0..1000 {if let Some(_p)=a.try_enter(){assert!(a.active.load(Ordering::Acquire)<=2);std::thread::yield_now();}}});}});
        assert_eq!(a.active.load(Ordering::Acquire),0);
    }
}
