use crate::{faiss::FaissStore, mysql::Mysql, embedding::{vector_to_bytes, bytes_to_vector}};
use blake2::{Blake2b512, Digest};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, Duration};

struct Resident { key: String, built: Instant, index: FaissStore }
static CACHE: OnceLock<Mutex<Option<Resident>>> = OnceLock::new();
fn cache() -> &'static Mutex<Option<Resident>> { CACHE.get_or_init(|| Mutex::new(None)) }
fn hash(s: &str) -> String { format!("{:x}", Blake2b512::digest(s.as_bytes())) }
fn normalize(mut v: Vec<f32>) -> Option<Vec<f32>> {
    let norm = v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
    if !norm.is_finite() || norm == 0.0 || v.is_empty() || v.len() > 8192 { return None; }
    for x in &mut v { *x = (*x as f64 / norm) as f32; }
    Some(v)
}
pub fn invalidate() { if let Ok(mut guard) = cache().lock() { *guard = None; } }
pub fn count() -> usize { cache().lock().ok().and_then(|g| g.as_ref().map(|r| r.index.len() as usize)).unwrap_or(0) }

pub fn find<F>(db: &Mysql, model: &str, version: &str, message: &str, embed: F) -> Option<String>
where F: Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String> {
    let key = hash(&format!("normalized-v1:{}:{}", model, version));
    let mut guard = cache().lock().ok()?;
    if !guard.as_ref().map(|r| r.key == key && r.built.elapsed() < Duration::from_secs(30)).unwrap_or(false) {
        let questions = db.fast_aq_semantic_questions().ok()?;
        if questions.is_empty() || questions.len() > 10000 { *guard = None; return None; }
        let mut index: Option<FaissStore> = None;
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
        *guard = Some(Resident { key, built: Instant::now(), index: index? });
    }
    let mut batch = embed(&[message.to_owned()], model).ok()?;
    if batch.len() != 1 { return None; }
    let query = normalize(batch.pop()?)?;
    let hits = guard.as_ref()?.index.search(&query, 2).ok()?;
    let (question, distance) = hits.first()?;
    // Unit-vector squared L2 = 2 - 2*cosine.
    if !distance.is_finite() || *distance > 0.20 { return None; }
    if hits.get(1).map(|(_, d)| !d.is_finite() || *d-*distance < 0.10).unwrap_or(false) { return None; }
    Some(question.clone())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn normalization() {
        assert_eq!(normalize(vec![3.,4.]), Some(vec![0.6,0.8]));
        assert!(normalize(vec![0.,0.]).is_none());
        assert!(normalize(vec![f32::NAN]).is_none());
    }
}
