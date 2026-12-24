# RULE-FASIE-BENCH-002 — Snapshot benchmark

Status: code registered; execution pending.

Production snapshot functions save_to/load_from are exercised in a unique temporary directory under an explicitly selected existing writable path. Five trials each at 100, 1000, 10000 vectors, 384 dimensions, deterministic synthetic data. Build excludes embedding and MySQL. Save includes file sync and checksums; restore includes checksum and sidecar validation and native FAISS load. Speedup = build_ms / verified_restore_ms. 100 query comparisons per trial; reject corrupted manifest. CSV reports individual trials and bytes. OS cache is not flushed; this is not a cold SSD benchmark. Directory metadata durability after power failure is not established. No production files are changed. Settings displays protocol and command, not measured results.

Sources: https://github.com/facebookresearch/faiss/wiki/Index-IO%2C-cloning-and-hyper-parameter-tuning ; https://doc.rust-lang.org/std/fs/struct.File.html#method.sync_all
