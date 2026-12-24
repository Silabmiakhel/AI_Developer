//! Independent reference algorithms for FAISS tests and benchmarks.

/// Independent pure-Rust brute-force squared-L2 reference (no FAISS).
/// Used to validate FAISS search correctness and measure HNSW recall.
pub fn reference_exact_l2(
    corpus: &[f32],
    dim: usize,
    query: &[f32],
    k: usize,
) -> Vec<(usize, f32)> {
    let n = corpus.len() / dim;
    let mut scored: Vec<(usize, f32)> = (0..n)
        .map(|i| {
            let mut sum = 0.0f32;
            for d in 0..dim {
                let diff = corpus[i * dim + d] - query[d];
                sum += diff * diff;
            }
            (i, sum)
        })
        .collect();
    scored.sort_by(|a, b| a.1.total_cmp(&b.1));
    scored.truncate(k);
    scored
}

#[path = "test_vectors.rs"]
mod test_vectors;
pub use self::test_vectors::deterministic_vectors;
