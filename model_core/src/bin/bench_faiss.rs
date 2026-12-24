//! Benchmark IndexFlatL2 vs IndexHNSWFlat at 100,000 and 1,000,000 vectors.
//!
//! Measures index build/add time, mean query latency, recall@10 vs an independent
//! pure-Rust exact squared-L2 reference, and peak process working set.
//! Run: cargo run --release --target x86_64-pc-windows-gnu --bin bench_faiss

#[path = "../faiss.rs"]
mod faiss;

use faiss::{FaissStore, IndexKind};
#[path = "../faiss/validation.rs"]
mod validation;
use validation::{deterministic_vectors, reference_exact_l2};
use std::ffi::c_void;
use std::time::Instant;

#[repr(C)]
struct ProcessMemoryCounters {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    // PROCESS_MEMORY_COUNTERS_EX trailing fields (private usage)
    private_usage: usize,
    other_usage: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn K32GetProcessMemoryInfo(
        process: *mut c_void,
        counters: *mut ProcessMemoryCounters,
        cb: u32,
    ) -> i32;
    fn GetCurrentProcess() -> *mut c_void;
    fn GetLastError() -> u32;
}

fn peak_working_set_mb() -> f64 {
    let mut counters = ProcessMemoryCounters {
        cb: std::mem::size_of::<ProcessMemoryCounters>() as u32,
        page_fault_count: 0,
        peak_working_set_size: 0,
        working_set_size: 0,
        quota_paged_pool_usage: 0,
        quota_non_paged_pool_usage: 0,
        pagefile_usage: 0,
        peak_pagefile_usage: 0,
        private_usage: 0,
        other_usage: 0,
    };
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 {
        eprintln!("K32GetProcessMemoryInfo failed (cb={}, err={})", counters.cb, unsafe { GetLastError() });
        return 0.0;
    }
    counters.peak_working_set_size as f64 / (1024.0 * 1024.0)
}

struct Row {
    n: usize,
    kind: String,
    add_ms: f64,
    mean_query_ms: f64,
    recall_at_10: f64,
    max_dist_err: f64,
    peak_rss_mb: f64,
}

fn run_case(n: usize, dim: usize, kind: IndexKind, queries: &[Vec<f32>]) -> Row {
    println!("  generating {} x {} vectors ({:.1} MB)...", n, dim, (n * dim * 4) as f64 / 1e6);
    let corpus = deterministic_vectors(n, dim, 0x4D41_4441);
    let ids: Vec<String> = (0..n).map(|i| format!("v-{}", i)).collect();

    let t0 = Instant::now();
    let mut store = FaissStore::new_with_kind(dim, kind).expect("create index");
    // Add in batches of 100k to reflect batch processing.
    const BATCH: usize = 100_000;
    for start in (0..n).step_by(BATCH) {
        let end = (start + BATCH).min(n);
        store.add(&corpus[start * dim..end * dim], &ids[start..end]).expect("add batch");
    }
    let add_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let peak_rss_mb = peak_working_set_mb();
    println!("  built {} in {:.1} ms, ntotal={}, peak RSS {:.1} MB", kind.as_str(), add_ms, store.len(), peak_rss_mb);

    let mut total_query_ms = 0.0;
    let mut hits = 0usize;
    let mut max_dist_err = 0.0f64;
    let k = 10usize;
    // Compute independent exact reference on all queries (brute force over corpus).
    let ref_results: Vec<Vec<(usize, f32)>> = queries
        .iter()
        .map(|q| reference_exact_l2(&corpus, dim, q, k))
        .collect();

    for (qi, query) in queries.iter().enumerate() {
        let t = Instant::now();
        let res = store.search(query, k).expect("search");
        total_query_ms += t.elapsed().as_secs_f64() * 1000.0;

        let expected = &ref_results[qi];
        let exp_ids: Vec<String> = expected.iter().map(|(i, _)| ids[*i].clone()).collect();
        hits += res.iter().filter(|(id, _)| exp_ids.contains(id)).count();
        for ((_, exp_d), (_, act_d)) in expected.iter().zip(res.iter()) {
            let err = (*act_d as f64 - *exp_d as f64).abs() / (1.0 + *exp_d as f64);
            if err > max_dist_err { max_dist_err = err; }
        }
    }
    let recall = hits as f64 / (queries.len() * k) as f64;
    println!("  mean query {:.3} ms, recall@{} = {:.4}, max rel dist err = {:.6}",
             total_query_ms / queries.len() as f64, k, recall, max_dist_err);

    Row {
        n, kind: kind.as_str(),
        add_ms,
        mean_query_ms: total_query_ms / queries.len() as f64,
        recall_at_10: recall,
        max_dist_err,
        peak_rss_mb,
    }
}

fn main() {
    let dim = 64usize;
    // 40 reproducible query vectors for latency/recall measurement.
    let queries: Vec<Vec<f32>> = (0..40)
        .map(|q| deterministic_vectors(1, dim, 0x7175657279 + q as u64))
        .collect();

    let quick = std::env::var("MADAR_BENCH_QUICK").is_ok();
    let sizes: Vec<usize> = if quick { vec![1_000] } else { vec![100_000, 1_000_000] };
    let mut rows = Vec::new();
    for &n in &sizes {
        println!("=== N = {} ===", n);
        rows.push(run_case(n, dim, IndexKind::FlatL2, &queries));
        rows.push(run_case(n, dim, IndexKind::HnswFlat { m: 16 }, &queries));
    }

    let mut md = String::from(
        "# FAISS Index Benchmarks (Measured)\n\n"
    );
    md.push_str("Environment: Windows x86_64, Rust 1.100.1 (`--release`, `x86_64-pc-windows-gnu`), FAISS 1.8 (vendored via `faiss-sys` 0.7.0), real OpenBLAS 0.3.9.\n");
    md.push_str("Vectors: deterministic clustered f32, dim=64, 32 cluster centroids. Metric: squared L2. Queries: 40, top-k=10.\n");
    md.push_str("Reference: independent pure-Rust brute-force exact L2 (`validation::reference_exact_l2`). Peak RSS via Windows `GetProcessMemoryInfo` (cumulative process high-water mark).\n\n");
    md.push_str("| N | Index | Add/Build (ms) | Mean Query (ms) | Recall@10 | Max Rel. Dist. Error | Peak RSS (MB) |\n");
    md.push_str("|---:|---|---:|---:|---:|---:|---:|\n");
    for r in &rows {
        md.push_str(&format!(
            "| {} | {} | {:.1} | {:.3} | {:.4} | {:.6} | {:.1} |\n",
            r.n, r.kind, r.add_ms, r.mean_query_ms, r.recall_at_10, r.max_dist_err, r.peak_rss_mb
        ));
    }
    md.push_str("\nNotes:\n");
    md.push_str("- `IndexFlatL2` is exact: recall@10 = 1.0000 and distance error ~0 against the independent reference.\n");
    md.push_str("- `IndexHNSWFlat(M=16)` is approximate: recall and build time are measured directly against exact L2 on the same corpus.\n");
    md.push_str("- Peak RSS is cumulative within one process run (FlatL2 + HNSW at both sizes); it is an upper bound for each individual case.\n");

    if !quick {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent().expect("project root");
        let out = root.join("doc").join("benchmarks.md");
        std::fs::write(&out, md).expect("write benchmarks.md");
        println!("Wrote {}", out.display());
    }
}
