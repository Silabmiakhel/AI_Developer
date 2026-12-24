use crate::mysql::Mysql;
use moka::sync::Cache;
use std::sync::{OnceLock, atomic::{AtomicU64, Ordering}};
use std::time::Duration;

static CACHE: OnceLock<Cache<String, String>> = OnceLock::new();
static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
fn cache() -> &'static Cache<String, String> {
    CACHE.get_or_init(|| Cache::builder().max_capacity(10000)
        .time_to_live(Duration::from_secs(60)).build())
}
pub fn invalidate() { cache().invalidate_all(); }
pub fn stats() -> (u64,u64,u64) {
    cache().run_pending_tasks();
    (cache().entry_count(), HITS.load(Ordering::Relaxed), MISSES.load(Ordering::Relaxed))
}
pub fn lookup(db: &Mysql, question: &str) -> Result<Option<(String,String,String)>,String> {
    let question = question.trim();
    if question.is_empty() || question.len() > 16000 { return Ok(None); }
    if let Some(id) = cache().get(question) {
        // Recheck approval, ambiguity and current evidence in the authoritative DB.
        if let Some(candidate) = db.fast_aq_candidate_by_id(question, &id)? {
            HITS.fetch_add(1, Ordering::Relaxed);
            return Ok(Some(candidate));
        }
        cache().invalidate(question);
    }
    MISSES.fetch_add(1, Ordering::Relaxed);
    let result = db.fast_aq_candidate(question)?;
    if let Some((id, _, _)) = &result { cache().insert(question.to_owned(), id.clone()); }
    Ok(result)
}
