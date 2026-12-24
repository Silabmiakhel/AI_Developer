use std::sync::atomic::{AtomicUsize,AtomicU64,Ordering};
pub struct Admission {
    limit:usize,
    active:AtomicUsize,
    rejected:AtomicU64,
}
pub struct Permit<'a>(&'a Admission);
impl Admission {
    pub const fn new(limit:usize)->Self { Self{limit,active:AtomicUsize::new(0),rejected:AtomicU64::new(0)} }
    pub fn try_enter(&self)->Option<Permit<'_>> {
        if self.active.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n| if n<self.limit {Some(n+1)} else {None}).is_ok() {Some(Permit(self))}
        else {self.rejected.fetch_add(1,Ordering::Relaxed);None}
    }
    pub fn status_json(&self)->String {
        format!("{{\"limit\":{},\"active\":{},\"rejected\":{},\"queue\":false}}",self.limit,self.active.load(Ordering::Acquire),self.rejected.load(Ordering::Relaxed))
    }
}
impl Drop for Permit<'_> { fn drop(&mut self) {self.0.active.fetch_sub(1,Ordering::AcqRel);} }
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
    #[test] fn concurrent_bound() {
        let a=Admission::new(2);
        std::thread::scope(|s| {for _ in 0..8 {let a=&a;s.spawn(move||{for _ in 0..1000 {if let Some(_p)=a.try_enter(){assert!(a.active.load(Ordering::Acquire)<=2);std::thread::yield_now();}}});}});
        assert_eq!(a.active.load(Ordering::Acquire),0);
    }
}
