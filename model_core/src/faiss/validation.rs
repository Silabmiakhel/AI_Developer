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

/// Deterministic LCG pseudo-random generator for reproducible benchmarks/tests.
pub fn deterministic_vectors(n: usize, dim: usize, seed: u64) -> Vec<f32> {
    let mut state = seed;
    let mut out = Vec::with_capacity(n * dim);
    for i in 0..n {
        // 32 cluster centroids so approximate search has structure to exploit.
        let cluster = (i % 32) as f32;
        for d in 0..dim {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = ((state >> 33) as f32) / ((1u64 << 31) as f32); // [0,1)
            let centroid = ((cluster * 7.13 + d as f32 * 0.37).sin()) * 2.0;
            out.push(centroid + (r - 0.5) * 0.8);
        }
    }
    out
}
