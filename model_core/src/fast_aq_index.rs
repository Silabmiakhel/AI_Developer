use crate::{faiss::FaissStore, mysql::Mysql, embedding::{vector_to_bytes, bytes_to_vector}};
use blake2::{Blake2b512, Digest};
use std::sync::{Arc, Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering};
use arc_swap::ArcSwapOption;
use crate::fast_aq_snapshot;
static SNAPSHOT_HITS: AtomicU64 = AtomicU64::new(0);
static SNAPSHOT_SAVE_ERRORS: AtomicU64 = AtomicU64::new(0);
pub fn snapshot_stats() -> (u64,u64) { (SNAPSHOT_HITS.load(Ordering::Relaxed), SNAPSHOT_SAVE_ERRORS.load(Ordering::Relaxed)) }
use std::time::Duration;

struct Resident { key: String, fingerprint: String, generation: u64, index: FaissStore }
static CACHE: OnceLock<ArcSwapOption<Resident>> = OnceLock::new();
static BUILD: Mutex<()> = Mutex::new(());
static PUBLISH: Mutex<()> = Mutex::new(());
static GENERATION: AtomicU64 = AtomicU64::new(0);
fn cache() -> &'static ArcSwapOption<Resident> { CACHE.get_or_init(ArcSwapOption::empty) }
fn hash(s: &str) -> String { format!("{:x}", Blake2b512::digest(s.as_bytes())) }
fn normalize(mut v: Vec<f32>) -> Option<Vec<f32>> {
    let norm = v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
    if !norm.is_finite() || norm == 0.0 || v.is_empty() || v.len() > 8192 { return None; }
    for x in &mut v { *x = (*x as f64 / norm) as f32; }
    Some(v)
}
pub fn invalidate() {
    if let Ok(_publish) = PUBLISH.lock() {
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
    let (lock, cv) = wake();
    if let Ok(mut pending) = lock.lock() { *pending = true; cv.notify_one(); }
}
pub fn count() -> usize { cache().load_full().map(|r| r.index.len() as usize).unwrap_or(0) }
pub fn generation() -> u64 { GENERATION.load(Ordering::Acquire) }
pub fn active_generation() -> Option<u64> { cache().load_full().map(|r| r.generation) }
pub fn rebuilding() -> bool { BUILD.try_lock().is_err() }

static WAKE: OnceLock<(Mutex<bool>, std::sync::Condvar)> = OnceLock::new();
static WORKER_STARTED: OnceLock<()> = OnceLock::new();
static WORKER_ERRORS: AtomicU64 = AtomicU64::new(0);
static WORKER_RUNS: AtomicU64 = AtomicU64::new(0);
fn wake() -> &'static (Mutex<bool>, std::sync::Condvar) {
    WAKE.get_or_init(|| (Mutex::new(false), std::sync::Condvar::new()))
}
pub fn worker_stats() -> (bool,u64,u64) {
    (WORKER_STARTED.get().is_some(), WORKER_RUNS.load(Ordering::Relaxed), WORKER_ERRORS.load(Ordering::Relaxed))
}
pub fn start_worker(db: Arc<Mysql>, model: String, version: String,
    embed: Arc<dyn Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String> + Send + Sync>) {
    if WORKER_STARTED.set(()).is_err() { return; }
    std::thread::spawn(move || loop {
        WORKER_RUNS.fetch_add(1, Ordering::Relaxed);
        if refresh(&db, &model, &version, embed.as_ref()).is_none() {
            WORKER_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
        let (lock, cv) = wake();
        let Ok(pending) = lock.lock() else { break; };
        let Ok((mut pending, _)) = cv.wait_timeout_while(pending, Duration::from_secs(30), |p| !*p) else { break; };
        *pending = false;
    });
}
fn refresh<F>(db: &Mysql, model: &str, version: &str, embed: &F) -> Option<()>
where F: Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String> + ?Sized {
    let key = hash(&format!("normalized-v1:{}:{}", model, version));
    let _builder = BUILD.lock().ok()?;
    let generation = GENERATION.load(Ordering::Acquire);
        let questions = db.fast_aq_semantic_questions().ok()?;
        if questions.len() > 10000 { return None; }
        if questions.is_empty() {
            let _publish = PUBLISH.lock().ok()?;
            if GENERATION.load(Ordering::Acquire) == generation { cache().store(None); }
            return Some(());
        }
        let snapshot_key = fast_aq_snapshot::fingerprint(&key, &questions);
        if cache().load_full().is_some_and(|r| r.fingerprint == snapshot_key && r.generation == generation) { return Some(()); }
        let mut index = fast_aq_snapshot::load(&snapshot_key, &questions);
        if index.is_some() {
            SNAPSHOT_HITS.fetch_add(1, Ordering::Relaxed);
        } else {
        for q in questions {
            let qkey = hash(&q);
            let cached = db.fast_aq_vector(&key, &qkey).ok()?;
            let v = match cached {
                Some(blob) => normalize(bytes_to_vector(&blob, blob.len()/4).ok()?)?,
                None => {
                    let mut batch = embed(&[q.clone()], model).ok()?;
                    if batch.len() != 1 { return None; }
                    let v = normalize(batch.pop()?)?;
                    db.save_fast_aq_vector(&key, &qkey, &vector_to_bytes(&v)).ok()?;
                    v
                }
            };
            if index.is_none() { index = Some(FaissStore::new(v.len()).ok()?); }
            index.as_mut()?.add(&v, &[q]).ok()?;
        }
        if let Some(ref built) = index {
            if fast_aq_snapshot::save(&snapshot_key, built).is_err() {
                SNAPSHOT_SAVE_ERRORS.fetch_add(1, Ordering::Relaxed);
            }
        }
        }
        let next = Arc::new(Resident { key: key.clone(), generation, fingerprint: snapshot_key, index: index? });
        let _publish = PUBLISH.lock().ok()?;
        if GENERATION.load(Ordering::Acquire) == generation { cache().store(Some(next)); }

    Some(())
}
pub fn find<F>(_db: &Mysql, model: &str, version: &str, message: &str, embed: F) -> Option<String>
where F: Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String> {
    let key = hash(&format!("normalized-v1:{}:{}", model, version));
    // Readers retain their own immutable snapshot even while another thread publishes.
    let snapshot = cache().load_full()?;
    if snapshot.key != key { return None; }
    let mut batch = embed(&[message.to_owned()], model).ok()?;
    if batch.len() != 1 { return None; }
    let query = normalize(batch.pop()?)?;
    let hits = snapshot.index.search(&query, 2).ok()?;
    let (question, distance) = hits.first()?;
    // Unit-vector squared L2 = 2 - 2*cosine.
    if !distance.is_finite() || *distance > 0.20 { return None; }
    if hits.get(1).map(|(_, d)| !d.is_finite() || *d-*distance < 0.10).unwrap_or(false) { return None; }
    Some(question.clone())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn old_snapshot_survives_atomic_publication() {
        let slot = ArcSwapOption::from(Some(Arc::new(10u64)));
        let reader = slot.load_full().unwrap();
        let writer = std::thread::spawn(move || {
            slot.store(Some(Arc::new(20u64)));
            assert_eq!(*slot.load_full().unwrap(), 20);
        });
        writer.join().unwrap();
        assert_eq!(*reader, 10);
    }
    #[test] fn normalization() {
        assert_eq!(normalize(vec![3.,4.]), Some(vec![0.6,0.8]));
        assert!(normalize(vec![0.,0.]).is_none());
        assert!(normalize(vec![f32::NAN]).is_none());
    }
}
