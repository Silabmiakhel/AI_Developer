//! Separate lifecycle leases; acquire generation before embedding before AppState.
use std::sync::{Mutex,MutexGuard};
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
static GENERATION:Mutex<()>=Mutex::new(());
static EMBEDDING:Mutex<()>=Mutex::new(());
static REUSE:AtomicU64=AtomicU64::new(0);
static STARTS:AtomicU64=AtomicU64::new(0);
pub fn generation()->Result<MutexGuard<'static,()>,String>{GENERATION.lock().map_err(|_|"Generation lifecycle lock poisoned".into())}
pub fn embedding()->Result<MutexGuard<'static,()>,String>{EMBEDDING.lock().map_err(|_|"Embedding lifecycle lock poisoned".into())}
pub fn reused(){REUSE.fetch_add(1,Relaxed);}
pub fn started(){STARTS.fetch_add(1,Relaxed);}
pub fn status_json()->String{format!("{{\"embedding_reuses\":{},\"embedding_starts\":{},\"exclusive_embedding\":true,\"adaptive_eviction\":false}}",REUSE.load(Relaxed),STARTS.load(Relaxed))}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn exclusive_lease(){
        let guard=embedding().unwrap();
        assert!(std::thread::spawn(||EMBEDDING.try_lock().is_err()).join().unwrap());
        drop(guard);
        assert!(EMBEDDING.try_lock().is_ok());
    }
}
