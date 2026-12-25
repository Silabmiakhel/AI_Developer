//! Embedding algorithms (pure Rust): deterministic BLAKE2b hash embedding
//! plus a model-backed batch interface that delegates to the Rust embedding
//! server (llama-server `--embeddings`).

use blake2::{Blake2b512, Digest};
use std::collections::HashMap;

pub const DEFAULT_LOCAL_DIM: usize = 128;

const STOPWORDS: &[&str] = &[
    "the", "a", "an", "and", "or", "of", "to", "in", "on", "for", "with", "is", "are",
    "was", "were", "be", "been", "by", "as", "at", "from", "that", "this", "it", "its",
    "not", "but", "can", "will", "have", "has", "had", "their", "which", "what", "how",
    "و", "در", "به", "از", "که", "این", "آن", "با", "برای", "می", "است", "هست", "های",
    "ها", "را", " یا ", "کر", "renal", "a", "an", "the",
];

/// Normalize and tokenize mixed Persian/Arabic/English text.
pub fn tokenize(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    let mut cur = String::new();
    // Technical symbol tokens survive: a letter/digit run followed by '+'
    // or '#' (C++, C#, F#) is kept as one token instead of being dropped by
    // the >= 2 alphanumeric rule, which used to erase "C++" entirely and
    // make such questions unanswerable. Plain single letters stay dropped.
    let mut flush = |cur: &mut String, out: &mut Vec<String>| {
        if cur.is_empty() { return; }
        let technical = cur.contains('+') || cur.contains('#');
        if technical || (cur.chars().count() >= 2 && !STOPWORDS.contains(&cur.as_str())) {
            out.push(std::mem::take(cur));
        } else {
            cur.clear();
        }
    };
    for ch in lower.chars() {
        if ch.is_alphanumeric() || ((ch == '+' || ch == '#') && !cur.is_empty()) {
            cur.push(ch);
        } else {
            flush(&mut cur, &mut out);
        }
    }
    flush(&mut cur, &mut out);
    out
}

/// Deterministic 128-dim BLAKE2b feature-hash embedding with `1 + log(tf)` weighting
/// and L2 normalization. Works offline for Persian, Arabic and English.
pub fn local_hash_embedding(text: &str, dim: usize) -> Vec<f32> {
    let dim = dim.max(16);
    let mut vec = vec![0.0f32; dim];
    let mut tf: HashMap<String, u32> = HashMap::new();
    for t in tokenize(text) {
        *tf.entry(t).or_insert(0) += 1;
    }
    for (token, count) in tf {
        let mut hasher = Blake2b512::new();
        hasher.update(token.as_bytes());
        let digest = hasher.finalize();
        let bucket = u64::from_le_bytes(digest[0..8].try_into().unwrap()) as usize % dim;
        let sign = if digest[8] & 1 == 0 { 1.0f32 } else { -1.0f32 };
        let weight = 1.0 + (count as f32).ln();
        vec[bucket] += sign * weight;
    }
    let norm = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in &mut vec { *x /= norm; }
    }
    vec
}

/// Convert f32 vector to little-endian bytes for MySQL `LONGBLOB`.
pub fn vector_to_bytes(v: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(v.len() * 4);
    for x in v { out.extend_from_slice(&x.to_le_bytes()); }
    out
}

/// Convert MySQL `LONGBLOB` bytes back to f32 vector.
pub fn bytes_to_vector(b: &[u8], dim: usize) -> Result<Vec<f32>, String> {
    if b.len() != dim * 4 {
        return Err(format!("vector blob length {} != dim {} * 4", b.len(), dim));
    }
    Ok((0..dim)
        .map(|i| f32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap()))
        .collect())
}

/// Embed a batch of texts. Uses the supplied Rust model-backed embedder when
/// `model_path` is configured, otherwise the offline deterministic hash embedder.
pub fn embed_batch<F>(
    texts: &[String],
    model_path: &Option<String>,
    batch_size: usize,
    model_embedder: F,
) -> Result<Vec<Vec<f32>>, String>
where
    F: Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String>,
{
    if texts.is_empty() { return Ok(Vec::new()); }
    let dim = DEFAULT_LOCAL_DIM;
    if let Some(path) = model_path.as_ref().filter(|p| !p.trim().is_empty()) {
        let mut all = Vec::with_capacity(texts.len());
        let bs = batch_size.max(1);
        for chunk in texts.chunks(bs) {
            let mut vectors = model_embedder(chunk, path)?;
            if vectors.len() != chunk.len() {
                return Err("model embedding returned wrong vector count".to_string());
            }
            all.append(&mut vectors);
        }
        return Ok(all);
    }
    Ok(texts.iter().map(|t| local_hash_embedding(t, dim)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_embedding_is_deterministic_and_normalized() {
        let a = local_hash_embedding("solar corona temperature", DEFAULT_LOCAL_DIM);
        let b = local_hash_embedding("solar corona temperature", DEFAULT_LOCAL_DIM);
        assert_eq!(a, b);
        assert_eq!(a.len(), DEFAULT_LOCAL_DIM);
        let norm = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-4);
        let c = local_hash_embedding("football world cup", DEFAULT_LOCAL_DIM);
        assert_ne!(a, c);
        let dot: f32 = a.iter().zip(c.iter()).map(|(x, y)| x * y).sum();
        assert!(dot.abs() < 0.6, "unexpectedly similar unrelated texts: {}", dot);
    }

    #[test]
    fn technical_symbol_tokens_survive() {
        let t = tokenize("What is C++ and C#? sha256+");
        assert!(t.contains(&"c++".to_string()), "{t:?}");
        assert!(t.contains(&"c#".to_string()), "{t:?}");
        assert!(t.contains(&"sha256+".to_string()), "{t:?}");
        assert!(!t.contains(&"c".to_string()), "{t:?}");
        assert!(!t.contains(&"what".to_string()), "{t:?}");
        let fa = tokenize("چیست C++");
        assert!(fa.contains(&"چیست".to_string()), "{fa:?}");
        assert!(fa.contains(&"c++".to_string()), "{fa:?}");
        // Plain single letters are still dropped (noise control unchanged).
        assert!(tokenize("a b c").is_empty());
        assert_eq!(tokenize("solar corona"), vec!["solar".to_string(), "corona".to_string()]);
    }

    #[test]
    fn blob_roundtrip() {
        let v = local_hash_embedding("فیزیک خورشید", DEFAULT_LOCAL_DIM);
        let blob = vector_to_bytes(&v);
        let back = bytes_to_vector(&blob, DEFAULT_LOCAL_DIM).unwrap();
        assert_eq!(v, back);
    }
}
