# ARCH-UEGDI-001 — Graph engine, phase 1 baseline

Status: implementation baseline tested; production integration pending.
Source: model_core/src/kernel/evidence/{mod.rs,graph.rs}; src/bin/bench_evidence_graph.rs.

## Technology registry
- TECH-UEGDI-001: Rust HashMap/HashSet, expected constant-time lookup, not worst-case guarantee. https://doc.rust-lang.org/std/collections/struct.HashMap.html
- TECH-UEGDI-002: VecDeque FIFO traversal. https://doc.rust-lang.org/std/collections/struct.VecDeque.html
- TECH-UEGDI-003: BLAKE2b-512, length-prefixed evidence identity, RFC 7693. https://www.rfc-editor.org/rfc/rfc7693
- TECH-UEGDI-004: sysinfo process memory sampling; https://docs.rs/sysinfo/0.33/sysinfo/
- ALG-UEGDI-003: reverse adjacency; ALG-UEGDI-004: breadth-first impact traversal; ALG-UEGDI-005: reject cycles before mutation; ALG-UEGDI-006: Kahn topological ordering (affected induced subgraph). Reference DOI: https://doi.org/10.1145/368996.369025
- FN-UEGDI-001 connect; 002 affected; 003 impact_order; 004 validate; 005 with_identity_budget; 006 identity_bytes.
- RULE-UEGDI-001 node limit; 002 edge limit; 003 duplicate edge idempotence; 004 logical identity payload budget.
- VAL-UEGDI-001..007: identity, endpoint, edge count, capacity, cycle, overflow, payload accounting.

Expected traversal and validation time O(V+E), auxiliary O(V), subject to hash table behavior and bounded identifier length. Insertion cycle checking can be expensive for adversarial insertion orders. Independent prerequisites outside the impacted subgraph require validation. Identity byte accounting excludes allocation overhead and temporary workspaces.

## User-reported Windows GNU release validation
Six evidence tests passed, exit code 0, 0.10 seconds, 34 filtered. Benchmark at c16dc27, 21 samples per size, binary tree, microseconds, process memory bytes:
```csv
nodes,edges,build_us,validate_us,impact_p50_us,impact_p95_us,order_p50_us,order_p95_us,identity_bytes,rss_before_bytes,rss_after_bytes
1000,999,5496,273,336,392,820,883,5779,11616256,13074432
10000,9999,95121,3544,3476,6365,9693,15836,77779,12976128,15372288
100000,99999,1067860,86962,49709,78986,194252,223940,977779,13459456,34340864
```
Hardware and compiler version not supplied. Process memory samples are not graph-only or peak memory. No dense DAG, adversarial insertion, concurrent workload or production SLA demonstrated. References listed for follow-up verification, not independently fetched in this run.

## Remaining gates
Broader graph workload benchmarks, actual resource budget policy, durable MySQL transactions, version invalidation, live answer/deputy integration, website settings and benchmark controls, regression validation. Do not claim production readiness.
