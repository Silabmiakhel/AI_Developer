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
