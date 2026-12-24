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

## Numeric engine selection evidence (phase 1.8.5)
Decision: select NumericGraph as production candidate, using from_batch for initial load and connect for incremental insertion. Keep DependencyGraph as reference until dependency audit and test-only isolation. Production integration is not yet complete.
Sources: model_core/src/kernel/evidence/{interning.rs,numeric_graph.rs}; model_core/src/bin/bench_graph_compare.rs; model_core/scripts/bench_graph_compare.ps1.
TECH-UEGDI-005: Arc<str> shared identities and u32 process-local NodeId; https://doc.rust-lang.org/std/sync/struct.Arc.html
ALG-UEGDI-007: registration-order fast path; ALG-UEGDI-008: cached Kahn ranks with invalidation; ALG-UEGDI-009: opt-in batched rank recovery; ALG-UEGDI-010: private bulk construction followed by global Kahn validation.
FN-UEGDI-017 set_rebuild_interval; FN-UEGDI-018 from_batch; MEM-UEGDI-009 rank_capacity_bytes.
Independent test oracle: Warshall transitive closure, https://doi.org/10.1145/321105.321107. References not independently retrieved in this run.
User-reported release tests at 72a407a: 17 passed, 0 failed, 34 filtered, 0.55s, exit 0, 15 warnings.
Ordered benchmark at bf96c8a (build microseconds; TIMEOUT means whole process exceeded 120 seconds, not a measured build time):
```csv
shape,nodes,edges,string_build_us,numeric_build_us
tree,1000,999,3584,762
tree,10000,9999,56701,13245
tree,100000,99999,788191,81178
chain,1000,999,158158,899
chain,10000,9999,19198218,6911
chain,100000,99999,TIMEOUT,87636
layered,1000,7943,6102757,2048
layered,10000,79943,TIMEOUT,22190
layered,100000,799943,TIMEOUT,237805
```
Shuffled registration at c6c2b12, 1000 nodes, build microseconds:
```csv
shape,interval0,interval64,interval256
tree,1373,1919,1664
chain,31005,33223,32096
layered,769033,738859,718620
```
Bulk shuffled registration at 118c5c7, user-reported Windows GNU release:
```csv
shape,nodes,edges,build_us,impact_p50_us,impact_p95_us,order_p50_us,order_p95_us,payload_bytes,rss_before,rss_built,rss_after
tree,1000,999,846,174,229,192,305,131996,11022336,12623872,13193216
tree,10000,9999,7747,2371,2697,2844,3227,1319996,12644352,18305024,18436096
tree,100000,99999,109878,39679,48959,49655,57861,13199996,30167040,60780544,71188480
chain,1000,999,943,183,304,206,312,131996,10780672,12607488,12898304
chain,10000,9999,7830,2852,4072,3517,4032,1319996,12632064,17825792,18370560
chain,100000,99999,120706,42522,52220,66954,74620,13199996,30269440,64196608,74174464
layered,1000,7943,2783,389,892,663,880,159772,10833920,13090816,13557760
layered,10000,79943,25743,4088,5091,7094,7889,1599772,13848576,19525632,20152320
layered,100000,799943,289493,60728,70264,112858,132347,15999772,41598976,81473536,91578368
```
Build times are single measurements; traversal uses 21 measured samples after warmup. Shuffled bulk vs shuffled incremental at 1K: 1.62x tree, 32.88x chain, 276.33x layered. Keep automatic recovery disabled by default: fixed intervals show mixed results. Bulk validation expected O(V+E) under average hash behavior and bounded identities. Logical payload excludes rank storage and allocator overhead; RSS is sampled process memory, not peak. Hardware/compiler details missing. No large shuffled incremental baseline, concurrent load, durable persistence, hard RAM limit or production SLA demonstrated.
Next gate: dependency audit, isolate reference engine, numeric consistency validation and regression tests before phase 2.

## Phase 1.8.6 — isolation and consistency validation
D.1 evidence record; final regression and cleanup gates remain open.

- Dependency audit: user-reported git grep at ef81519 found the string graph only in its own implementation/tests, two standalone benchmark binaries, evidence/mod.rs, and numeric_graph.rs comparative tests. At 9226fff the core reference module was restricted to cfg(test); standalone benchmarks retain explicit path imports. TECH-UEGDI-006: Rust conditional compilation, https://doc.rust-lang.org/reference/conditional-compilation.html (reference not independently retrieved).
- FN-UEGDI-019: IdentityRegistry::validate (c772ed7). VAL-REG-001..007 respectively node capacity, mapping cardinality, identity validity, index/name round trip, checked arithmetic, byte accounting, logical identity budget. Expected O(V) time and O(1) auxiliary space with bounded identity length and average hash lookup.
- FN-UEGDI-020: NumericGraph::validate (b35b3f5). VAL-GRAPH-001..010 respectively registry consistency, adjacency cardinality, edge capacity, logical payload budget, endpoint validity, self-loop rejection, rank validity/order, duplicate rank rejection, edge accounting, cycle detection. ALG-UEGDI-011: read-only certificate validation using registration order or a verified rank permutation; Kahn fallback when neither certificate exists. Expected O(V+E) time under normal hash behavior (HashSet iteration also depends on allocated capacity), O(V) auxiliary space. Checked allocation for workspace and queue. No mutation of graph.
- TEST-UEGDI-019..021 (f409e9e): rejects_corrupt_graph_accounting, rejects_corrupt_graph_endpoints_and_cycles, rejects_corrupt_rank_certificates. Thirteen rejection assertions plus valid rank restoration. Fault injection uses only in-memory test fixtures.
- User-reported Windows GNU release evidence: c772ed7: 18 passed, 0 failed, 0.54s; b35b3f5: 19 passed, 0 failed, 0.54s; f409e9e: 22 passed, 0 failed, 0.54s. Each exit 0, 34 filtered, 15 warnings. These are targeted evidence tests, not full regression results.
- Remaining limitations: validation not wired into production persistence or answer flow; no hard RAM cap, recovery failure telemetry, or comprehensive corruption proof. Keep reference code for independent regression and reproducibility. Do not remove future-use code solely because of dead_code warnings.
- Next: D.2 dependency and cleanup review, D.3 all-target regression, D.4 phase acceptance before MySQL persistence. No database or runtime settings changed in D.1.


## D.4 — Phase 1 final engineering record (2026-12-24)
Status: phase 1 implementation and scoped regression passed; production integration pending. Historical records above remain unchanged. Evidence is user-reported local execution, not independently reproduced by the documentation author.

### Change ledger
| Commit | Scope |
|---|---|
| 6f617ad | FN-UEGDI-021 insert_checked_edge: shared private insertion path; caller checks retained |
| 9027202, 2fe3386 | Remove unused main/pipeline imports |
| a9e18e6 | Remove unused private route parameters and update callers |
| 52a6364 | Remove unused JSON helpers as_i64, get_i64, format_f64_array, format_str_array |
| 69a773d | Remove unused document chapter_at, heading_at, page_map and BTreeMap import |
| f1cff8d | Remove unused FAISS is_empty and free indexes_dir; pipeline method retained |
| 4e4c800 | Remove unused multipart part content_type field and parsing |
| 0129361 | Remove unused benchmark Row.dim |
| 4893915, 861486f, 84763bf, cb9ea73, 5e3027d, ebfe655 | Extract FAISS independent validation helpers and restrict production module to tests |
| 3267dd4 | Restrict fast_aq_semantic module to tests |
| 44987d3, 327f2ff | Shared lib.rs exposes faiss, json, fast_aq_snapshot; main consumes library |
| e28ee9f, 65ae7c5, 557c60b, 51854d1, 7368d4e | Migrate five benchmarks to shared library |
| 15492ec, 4cb4ae7, eb03efc | Separate deterministic vector generator into faiss/test_vectors.rs |
| 748b92a | Validate graph comparison after timed samples and final RSS capture, before CSV publication |
| 4ef7536, ed71255 | Centralize reference graph constructors; explicit unchanged usize::MAX budget in comparison |
| 4dc8134 | Scheduler atomic fetch_update replaced with try_update; ordering and permit policy retained |

### Engineering registry additions
- TECH-UEGDI-007: Cargo shared library and binary targets, package madar-model-core, edition 2021. https://doc.rust-lang.org/cargo/reference/cargo-targets.html
- TECH-UEGDI-008: AtomicUsize::try_update; AcqRel success and Acquire failure ordering retained; RAII Permit releases capacity. https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html#method.try_update
- TECH-UEGDI-009: FAISS native static bindings and independent Rust squared-L2 reference; https://github.com/facebookresearch/faiss
- FN-UEGDI-022: benchmark structural validation gate (existing validate methods, no new graph algorithm).
- FN-UEGDI-023: reference graph constructor initialization shared by new and with_identity_budget.
- RULE-UEGDI-010: invalid benchmark graph must not publish successful CSV; validation outside recorded samples, but counts toward process timeout.
- RULE-UEGDI-011: preserve approved future-use capabilities; no blanket allow(dead_code).
- TEST-UEGDI-022: final all-library/all-binary scoped regression.
- Existing deterministic_vectors and reference_exact_l2 algorithms unchanged by extraction; no new production settings introduced.
- References above are official documentation links for traceability; not independently fetched during this record.

### Post-validation benchmark (748b92a)
User-reported ordered tree, 1000 nodes, 999 edges, recovery interval 0; microseconds and bytes:
```csv
engine,build_us,impact_p50_us,impact_p95_us,order_p50_us,order_p95_us,payload_bytes,rss_before,rss_built,rss_after
string,6243,542,676,1358,1525,255872,10694656,12546048,13668352
numeric,1606,354,385,409,542,131996,10768384,13082624,13049856
bulk,1149,273,347,289,359,131996,10727424,12623872,13176832
```
All three modes completed. Bulk build 5.43x faster than string in this single run; logical payload 48.41% smaller. Not a general speed or RAM guarantee.

### Final regression (4dc8134)
Environment: Windows GNU x86_64; rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1 (3acc79c0c 2026-11-05), stable-x86_64-pc-windows-gnu. No declared rust-version in Cargo.toml; older compiler compatibility unverified.
```powershell
cargo check --all-targets --target x86_64-pc-windows-gnu
cargo test --release --target x86_64-pc-windows-gnu --lib --bins -- --skip mysql::tests::mysql_connects_and_init_schema
```
Check: exit 0, 0.93s, main binary 14 dead-code warnings (UEGDI 7, CISC 5, CCVCE 2), no benchmark or deprecated API warnings. Initial main count 33; reduction 19/33 = 57.58%, not a measured performance improvement.
Final test: exit 0, 84 passed, 0 failed, 1 filtered. Cargo release finish 0.28s (incremental). 
| Target | Passed | Reported test seconds |
|---|---:|---:|
| lib | 7 | 0.02 |
| bench_concurrency | 0 | 0.00 |
| bench_evidence_graph | 5 | 0.04 |
| bench_faiss | 0 | 0.00 |
| bench_fast_aq | 1 | 0.00 |
| bench_graph_compare | 21 | 0.51 |
| bench_moka | 2 | 0.10 |
| bench_multilingual | 0 | 0.00 |
| bench_snapshot | 0 | 0.00 |
| main | 48 | 0.50 |
Sum of reported suite times 1.17s, not wall time. Counts are test executions, not unique tests. Previous 119 executions reduced by 35 through removal of repeated FAISS test compilation across six consumers and central execution in lib. Zero-test targets compiled but their main benchmark workloads were not exercised by cargo test. Dedicated scheduler tests 3/3, including 8 threads x 1000 attempts; reference graph 5/5; graph comparison 21/21. No claim of exhaustive concurrency proof.

### Acceptance and deferred gates
Phase 1 scoped engine implementation, reference isolation, comparative benchmarks, structural checks and regression accepted on supplied logs. NumericGraph remains production candidate, not live persistence. No database migration/deletion in this cleanup. MySQL schema test deliberately excluded; run only with isolated test database. No hard RAM guarantee, recovery failure telemetry, full live benchmark suite, full hardware profile, production SLA, or old-toolchain verification. Website settings for graph budgets, automatic recovery (default off), interval, rank memory, validation/rebuild/impact/benchmark controls and telemetry remain pending with operational integration. Do not expose inactive controls as functional. Phase 2 durable MySQL persistence requires separate implementation and validation; no later architecture started by this documentation change.
