# FAISS Index Benchmarks (Measured)

Environment: Windows x86_64, Rust 1.100.1 (`--release`, `x86_64-pc-windows-gnu`), FAISS 1.8 (vendored via `faiss-sys` 0.7.0), real OpenBLAS 0.3.9.
Vectors: deterministic clustered f32, dim=64, 32 cluster centroids. Metric: squared L2. Queries: 40, top-k=10.
Reference: independent pure-Rust brute-force exact L2 (`faiss::reference_exact_l2`). Peak RSS via Windows `GetProcessMemoryInfo` (cumulative process high-water mark).

| N | Index | Add/Build (ms) | Mean Query (ms) | Recall@10 | Max Rel. Dist. Error | Peak RSS (MB) |
|---:|---|---:|---:|---:|---:|---:|
| 100000 | IndexFlatL2 | 15.5 | 2.083 | 1.0000 | 0.000000 | 62.3 |
| 100000 | IndexHNSWFlat(M=16) | 2573.5 | 0.046 | 0.6275 | 0.104024 | 125.0 |
| 1000000 | IndexFlatL2 | 316.9 | 21.411 | 1.0000 | 0.000000 | 736.3 |
| 1000000 | IndexHNSWFlat(M=16) | 68433.4 | 0.761 | 0.3250 | 0.238580 | 1190.7 |

Notes:
- `IndexFlatL2` is exact: recall@10 = 1.0000 and distance error ~0 against the independent reference.
- `IndexHNSWFlat(M=16)` is approximate: recall and build time are measured directly against exact L2 on the same corpus.
- Peak RSS is cumulative within one process run (FlatL2 + HNSW at both sizes); it is an upper bound for each individual case.
