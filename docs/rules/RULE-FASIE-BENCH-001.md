# RULE-FASIE-BENCH-001 — Cache benchmark

Status: implemented, execution pending.

Technology: Rust, Moka 0.12 sync, sysinfo 0.33. Sources: https://docs.rs/moka/0.12/moka/ and https://docs.rs/sysinfo/0.33/sysinfo/ and https://rust-lang.github.io/api-guidelines/.

Run `cargo run --release --bin bench_moka`. Isolated synthetic integer keys, 100/1000/10000 capacity, 1/2/4 threads, five workloads, two seconds per workload. Latency sampled every 64 operations per thread; nearest-rank percentiles. Throughput = operations / elapsed seconds; hit rate = hits / reads (NA if no reads). RSS and CPU are process-wide, not incremental cache-only costs. Invalidation workload includes repeated absent keys. Insert workload overwrites existing keys. No MySQL, embedding or evidence validation is measured. No production cache is modified.

Validation gate: compile, run unit and integration tests, review unsafe FFI and concurrency, record reproducible benchmark environment and results before claiming performance. Apply the same gate to deputy modules. Website Settings describes benchmark parameters; CLI execution and CSV results only, no web execution or import yet.
