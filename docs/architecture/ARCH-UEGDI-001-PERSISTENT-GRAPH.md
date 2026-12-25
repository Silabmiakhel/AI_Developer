# UEGDI 2.2.2 — Persistent graph contract
Status: proposed contract; SQL implementation and validation pending.

## Identity boundaries
RULE-UEGDI-012: persistent node ID is an unsigned 64-bit database surrogate; runtime NodeId(u32) is snapshot-local and never persisted as a durable identity.
RULE-UEGDI-013: evidence digest is the existing 64-byte v1 EvidenceIdentity. It is not a logical node ID or a proof of truth.
RULE-UEGDI-014: logical keys are scoped by node kind and namespace; byte-exact comparison, no implicit Unicode normalization. Key encoding and maximum length must be finalized before DDL.
RULE-UEGDI-015: computational dependencies and semantic relationships are separate. Only computational dependencies enter NumericGraph; cycles rejected before publication. Semantic relations may be cyclic.
RULE-UEGDI-016: dependency direction is prerequisite -> dependent. Reverse impact traverses toward dependents.
RULE-UEGDI-017: durable references cannot silently retarget after source changes. Evidence versions and invalidation must be explicit.

## Candidate node kinds
Book, Chunk, Evidence, Claim, Experience, Skill, Capability. Numeric discriminants and source ownership mapping pending. No experience or skill becomes active solely by insertion into the graph.

## Candidate relationship classes
Computational: derived-from (stored prerequisite -> dependent), requires (same direction).
Semantic: related-to, supports, contradicts. Semantic relations do not automatically authorize inference or training.
Endpoint compatibility, uniqueness, deletion policy and provenance must be specified before SQL.

## Resource and governance requirements
Bound snapshot construction, enforce admission and resource budgets, validate before publication, expose counters and failures to admin. Preserve original books. No destructive migration authorized by this contract. Background learning remains governed and evidence-bound.

## Technology candidates
TECH-UEGDI-DB-003: MySQL InnoDB, BIGINT UNSIGNED durable IDs, binary keys, foreign keys and composite indexes. References (not independently retrieved in this step):
https://dev.mysql.com/doc/refman/8.0/en/integer-types.html
https://dev.mysql.com/doc/refman/8.0/en/binary-varbinary.html
https://dev.mysql.com/doc/refman/8.0/en/innodb-index-types.html

## Next gate
Finalize node key encoding, kind registry, endpoint rules and ownership before DDL. No schema changes, runtime changes, or performance claims in this contract step.

## 2.2.2.C — Rust contract validation
- FN-UEGDI-028 / e14d12a: NodeKind repr(u8), Book=1, Chunk=2, Evidence=3, Claim=4, Experience=5, Skill=6, Capability=7. Reject unknown codes; never reuse assigned codes.
- FN-UEGDI-029 / d5b3bb5: PersistentNodeId transparent NonZeroU64, zero rejected, full nonzero unsigned range, optional layout 8 bytes.
- FN-UEGDI-030 / c237820: borrowed LogicalKey(kind, namespace, local_key), UTF-8 byte-exact, nonempty, namespace <=64 bytes, local key <=128 bytes, Unicode control characters rejected. No normalization or heap allocation by constructor. Limits require source ownership audit before SQL.
- FN-UEGDI-031 / e5947d8: RelationKind repr(u8), DerivedFrom=1, Requires=2, RelatedTo=3, Supports=4, Contradicts=5. Only codes 1 and 2 are computational. Unknown codes rejected.
- c32b9a0: persistence/mod.rs; 0b41555: test-only registration in evidence/mod.rs.
- TECH-UEGDI-DB-004: Rust repr(u8), repr(transparent), NonZeroU64 and borrowed UTF-8 strings; no new dependencies. Reference: https://doc.rust-lang.org/std/num/type.NonZeroU64.html (not independently retrieved in this step).
- TEST-UEGDI-025: user-reported locked release targeted regression, Windows GNU: 7 passed, 0 failed, 53 filtered, 0.01s, exit 0; compile 13.18s. All-target check 3.36s, exit 0, unchanged 17 warnings.
Rust contract substage validated. No database writes or production integration. Source ownership, endpoint compatibility, durable version semantics and SQL constraints remain pending. Next gate: relationship integrity contract.

## 2.2.2.D.3.5 — OPT-02 native identity and shared engine
Status: implementation and targeted experiments validated; final regression pending.
- FN-UEGDI-037 RegistryContract (2dae1db); FN-038 string implementation (6093b2e); FN-040 NativeRegistry (a8880dc); checked dense u32 index (89af876); generic SharedGraph (ccc80f3); FN-041 shared batch builder (dbcc723); FN-042 borrowed persistent identity (9e3492b); native DependencyGate (12e5f21).
- Durable nonzero u64 keys map bijectively to snapshot-local u32 indices. Native registry uses HashMap and Vec; shared graph retains existing cycle checks, resource limits and topological validation. String adapter remains for comparison; removal requires dependency audit.
- TEST-UEGDI-028 (dfc44fe): independent Warshall closure, 8192 attempted insertions per engine, full-width keys, affected sets and native topological order. User-reported 48 passed, zero failed, one ignored, 0.81s; all-target check exit 0.
- BENCH-UEGDI-026 historical OPT-01.B baseline ready median microseconds (incremental/bulk): 1K 1472/1190; 10K 11226/12413; 100K 102723/183035. Five subsequent native process medians: 778/922; 8326/11299; 107600/89809. Cross-run variation prevents causal inference.
- BENCH-UEGDI-029 (67a5b09) bulk and BENCH-UEGDI-030 (5121be5) incremental: identical ordered inputs, chain/tree/local four-predecessor DAG, short/full decimal keys, 1K/10K/100K, 3 warmups and 21 measured samples per registry, alternating order, construction plus validation, nearest-rank P95. Complete user-reported runs: native P50 lower in 18/18 scenarios each; P95 lower in 17/18 bulk and 18/18 incremental. At 100K, bulk P50 string/native us (chain short/full, tree short/full, DAG short/full): 110670/67112,114472/65166,80894/54333,87794/48451,164962/139764,146324/100508. Incremental: 66131/42841,76117/42554,59831/40467,90414/47892,122839/99157,140748/92138. Full decimal logical identity payload 20 vs 8 bytes; short decimal payload may be smaller than native.
- BENCH-UEGDI-031 (25d3d6e): independent Windows test processes, full-width binary tree, sysinfo resident memory snapshots before build and after validation. User-reported bytes (before,after,delta): 10K string 13250560,18161664,4911104; native 13234176,16560128,3325952; 100K string 13266944,33329152,20062208; native 13406208,26775552,13369344. All four tests passed; all-target check exit 0. Delta reduction approximately 32.28% and 33.36%. One sample per mode/size, not peak or allocator-specific memory. Temporary string generation and allocator retention may affect RSS. No million-node measurement.
- TECH-UEGDI-DB-005: Rust associated types, static generic dispatch, NonZeroU64, HashMap, Vec, Instant, sysinfo 0.33.1. References (not independently retrieved): https://doc.rust-lang.org/reference/items/traits.html ; https://doc.rust-lang.org/std/num/type.NonZeroU64.html ; https://doc.rust-lang.org/std/collections/struct.HashMap.html ; https://doc.rust-lang.org/std/time/struct.Instant.html ; https://docs.rs/sysinfo/0.33.1/sysinfo/struct.Process.html#method.memory ; https://doi.org/10.1145/321105.321107 .
Decision: retain native identity for persistent gate. No claim of universal superiority, arbitrary insertion performance, peak memory or production concurrency. No DB migration or production wiring. Final targeted regression required before OPT-03. Future resource accounting and admin controls remain mandatory.

### OPT-02 final validation
User-reported Windows GNU locked all-target check: 1.05s, exit 0, existing warnings. Targeted release evidence regression: 48 passed, 0 failed, 4 ignored benchmarks, 27 filtered, 0.80s, exit 0. OPT-02 experimental implementation and validation complete. Production integration and remaining resource accounting deferred to their designated gates. Next: OPT-03 dense node kind storage.

## OPT-03 — Dense node kind storage
Status: experimental implementation and targeted validation complete; retain dense storage.
- FN-UEGDI-043 borrowed dense ID and constant-time node count (a03b3bb); FN-044 typed Vec<NodeKind> (2eb20d0, 0c96e7b); FN-045 reserve-before-register atomic logical alignment (e77a76a); FN-046 shared private batch completion (701e9e8). Bulk preserves input registration order, checks semantic compatibility and discards failed unpublished graphs. Removed redundant persistent-key kind HashMap. Dense indices remain graph-local. Kind allocation capacity may change on failed registration; hard memory accounting remains OPT-06.
- TEST-UEGDI-032 (07e3e9f): mixed seven kinds, shuffled registration, full-width IDs, duplicate/conflicting registration, semantic exclusion, affected sets, failure boundaries. User-reported locked Windows GNU all-target check 3.23s exit 0 (21 main warnings, 2 benchmark warnings); release evidence 53 passed, 0 failed, 4 ignored, 27 filtered, 1.00s, exit 0.
- BENCH-UEGDI-032 (db85553, bda7a71): isolated metadata build and persistent-key lookup using identical prebuilt native graph, 3 warmups, 21 measured samples, alternating order. User-reported CSV (n,mode,build P50/P95 us,lookup P50/P95 us,capacity,slot size): 1000 hash 130/135,52/53,1792,16; dense 5/9,51/52,1024,1; 10000 hash 1556/1978,623/716,14336,16; dense 43/62,686/1171,16384,1; 100000 hash 8121/15791,5307/10888,114688,16; dense 299/575,6077/14384,131072,1. One benchmark execution passed, exit 0, 1.10s. At 100K build P50 27.16x faster, lookup P50 14.51% slower. Capacity-times-slot estimate 92.86% lower at 100K; not allocator bytes.
- BENCH-UEGDI-033 (e7fb22e): fresh process per case, same prebuilt native registry, RSS before/after metadata construction and verification. User-reported bytes (before,after,delta): 10K hash 14155776,16445440,2289664; dense 14606336,16363520,1757184; 100K hash 21135360,25378816,4243456; dense 21676032,23449600,1773568. Four tests passed; delta reductions approximately 23.26% and 58.21%. One sample per case, not peak or allocator-specific memory; no million-node measurement.
- TECH-UEGDI-DB-006: Rust Vec<NodeKind>, repr(u8), checked indexing, try_reserve, HashMap comparison, sysinfo 0.33.1. References (not independently retrieved): https://doc.rust-lang.org/std/vec/struct.Vec.html ; https://doc.rust-lang.org/reference/type-layout.html ; https://doc.rust-lang.org/std/collections/struct.HashMap.html ; https://docs.rs/sysinfo/0.33.1/sysinfo/struct.Process.html#method.memory .
Decision: retain dense metadata for reduced storage and construction cost. Lookup regression motivates OPT-04 resolve-once contracts; causal attribution requires measurement. No claim of whole-gate speedup or production readiness. No DB writes or production wiring. Next: OPT-04 audit and eliminate redundant identity lookups; preserve safety, cycle checks, and compatibility.

### OPT-04.F — residual lookup audit
Retain RegistryContract::intern duplicate check in both registries. SharedGraph::register_with shares the first lookup with typed metadata preparation, but intern independently enforces registry uniqueness and fallible reserve before insertion. A new node therefore still incurs two explicit lookup calls plus map insertion; no claim of single hash probe. Standard Entry alone does not reuse a previous lookup across fallible map reservation. Do not remove uniqueness checks or introduce unchecked insertion solely to meet a lookup-count target. Revisit a stronger transactional registry API only if end-to-end measurements justify it. kind_of remains useful for regression assertions; no deletion of test coverage. Incremental and typed bulk edges resolve endpoints once; bulk error precedence may differ for multiply invalid inputs. B–E compilation and regression pending G; benchmark pending H.

### OPT-04.G–H — validation and benchmark evidence
FN-UEGDI-047 resolved connection (57e8948), FN-048 typed endpoint resolution (82de61e), FN-049 shared registration preparation (dd4e458,99304e3), FN-050 unpublished batch insertion (7a4e636,553c863). TEST-UEGDI-033 (d38ae77): user-reported locked all-target check exit 0; release evidence 56 passed, 0 failed, 6 ignored, 27 filtered, 1.03s, exit 0; compile 16.63s. Existing 21 main and 2 benchmark warnings.
BENCH-UEGDI-034 (2c04bd7): 18 paired scenarios, 3 warmups and 21 measured samples per mode, alternating order, current registration shared by both modes, ordered computational edges, construction plus validation. User-reported test passed, exit 0, 30.40s. Visible paired P50/P95 microseconds repeated -> resolved, order chain incremental/bulk, tree incremental/bulk, layered incremental/bulk:
1K: 940/1210->875/1650; 947/1485->929/1102; 899/1379->881/1045; 919/1442->890/1049; 2080/2635->1793/1874; 2097/2324->1858/2332.
10K: 6571/9454->5946/8657; 5505/12084->5491/11066; 4403/8960->4031/7762; 4670/5090->4297/4964; 12452/18558->9500/15606; 11059/21846->9773/19066.
100K: 47955/102909->44180/105154; 52084/60888->46464/69190; tree incremental both missing; tree bulk repeated 47311/52245, resolved missing; layered incremental repeated missing, resolved 96848/156739; layered bulk 113583/140114->96405/134163.
All 15 visible complete pairs improve P50; four worsen P95. Missing four CSV rows prevent full 18-pair conclusion. Registration optimization is not independently measured. Retain validated implementation provisionally; OPT-04.I final decision pending recovery of missing output. No production wiring or DB writes.

### OPT-04.I — final decision
Complete second BENCH-UEGDI-034 run, user-provided opt04-benchmark.txt: 1 passed, 0 failed, 89 filtered, 33.58s. Paired P50/P95 microseconds repeated -> resolved, order chain incremental/bulk, tree incremental/bulk, layered incremental/bulk:
1K: 1440/1783->1282/2791; 1063/1497->1027/8804; 672/1116->536/947; 834/1009->715/1354; 2345/3185->1815/2522; 2219/2767->1870/3350.
10K: 10139/19527->10399/15934; 12942/22814->11087/18719; 6911/15495->6537/13842; 4794/9991->4355/8543; 10863/21711->9170/19436; 11641/23607->10033/20305.
100K: 49034/122127->46296/78722; 70515/116862->65792/110024; 43062/71615->40788/73951; 47401/58808->42693/72762; 109849/156724->93025/163214; 118342/169323->99548/144687.
P50 improves 17/18; P95 improves 11/18. 100K P50 reductions approximately 5.58%,6.70%,5.28%,9.93%,15.32%,15.88%. 1K chain bulk P95 regression requires caution; no causal explanation established. First partial run retained separately, not merged with second run. Registration optimization not independently measured. TECH-UEGDI-DB-007: Rust graph-local typed indices, checked indexing, generic FnOnce preparation, borrow splitting, streaming batch, Kahn validation. References (not independently retrieved): https://doc.rust-lang.org/std/ops/trait.FnOnce.html ; https://doc.rust-lang.org/std/vec/struct.Vec.html ; https://doi.org/10.1145/368996.369025 .
Decision: retain resolve-once implementation. OPT-04 experimental stage complete based on targeted regression and paired edge-path benchmark; no universal latency or whole-core performance claim. No production wiring, database writes or new dependencies. Next OPT-05 audit immutable CSR snapshot feasibility against mutable adjacency, with independent validation and measured tradeoffs before selection.

### OPT-05.A — CSR feasibility audit
Current SharedGraph uses Vec<HashSet<NodeId>>, graph-local u32 IDs, BFS HashSet/VecDeque and induced Kahn HashMap. Preserve mutable graph and registry. Candidate immutable CSR uses checked offsets (initial usize on 64-bit target) and NodeId targets, prerequisite-to-dependent direction. Raw payload 8*(V+1)+4*E on 64-bit; excludes capacity, registry, kinds, workspace, old snapshots and build overlap. No production selection yet.
Plan: B isolated CSR storage and checked construction; C export from validated graph without intermediate edge list; D traversal with sparse baseline; E dense workspace candidate and deterministic topological validation; F independent differential tests including empty/isolated nodes, malformed offsets, bounds, duplicates, cycles and budgets; G paired build/traversal/memory benchmarks with sparse and dense reachable sets; H selection and documentation. Publication and generation consistency must be designed before production integration; ArcSwap publication must bind identity mapping and metadata to same snapshot generation. No cross-graph dense IDs. Account for concurrent readers and old generations under OPT-06. Do not claim CSR universally faster or retain duplicate implementations without measured purpose. TECH candidate references (not independently retrieved): https://www.boost.org/doc/libs/release/libs/graph/doc/compressed_sparse_row.html ; https://doc.rust-lang.org/std/vec/struct.Vec.html ; https://docs.rs/arc-swap/latest/arc_swap/ . No code or DB changes in audit.

### OPT-05.B–F — validated experimental implementation
FN-UEGDI-051 csr_storage.rs: checked CSR row construction, sorted targets, duplicate/self/bounds/count checks, logical payload budget and fallible reserve. FN-052 validated_rows in numeric_graph.rs; FN-053 from_graph in csr_storage.rs: validate and stream borrowed adjacency without temporary full edge list. FN-054 csr_traversal.rs: sparse BFS, HashSet and indexed Vec queue, visit limit. FN-055 csr_dense_workspace.rs: u64 bitset BFS with logical workspace budget and reserved queue; FN-056 induced Kahn with dense usize degrees, deterministic order, cycle rejection. TEST-UEGDI-035 csr_validation.rs: independent Warshall closure, 16 seeds, 24 nodes, 4096 proposed edges before filtering, 384 roots; exact payload/workspace boundaries. All experimental modules test-only.
User log at revision 658258a: all-target check 3.11s exit 0, main 21 warnings, standalone bench 2 warnings, bench test 1 warning (unused validated_rows). Release evidence 65 passed, 0 failed, 7 ignored, 27 filtered, 0.69s; standalone bench 23 passed, 0 failed, 0.70s; both exit 0. 88 successful executions, not unique tests. Later PSReadLine console exception after successful commands does not invalidate results. F complete. No speed claim, no production publication or DB integration. G pending paired benchmark of build, sparse/dense traversal, induced order and memory; compare equivalent output representations and distinguish raw payload from RSS.

### OPT-05.G.1 — BENCH-UEGDI-035 measured traversal
User release run: 1 passed, 0 failed, 99 filtered, 6.70s, exit 0; compile 21.32s. Missing three console rows recovered from same Tee output. Native registry, prebuilt graph, 3 warmups and 21 measured iterations, rotating engine order. Each cell below P50/P95 nanoseconds; M mutable (HashSet converted to Vec), S sparse CSR, D dense CSR. Export includes validation and memory_report. Tree middle and leaf both reach one node. Layered means up to four preceding parents, not a fully connected layered graph.
|N|Shape|Export|Wide M/S/D|Middle M/S/D|Leaf M/S/D|
|---|---|---|---|---|---|
|1000|chain|97000/98500|178400/182400;195500/207100;14500/14900|92200/141400;109600/178900;7800/16300|800/800;600/700;700/800|
|1000|tree|105000/267000|185600/290200;203500/443400;14200/28100|800/900;600/600;800/900|800/900;600/1000;700/800|
|1000|layered|340700/388100|400500/963700;346100/443200;33000/48600|189000/236500;176300/289100;17000/29600|800/800;600/700;700/800|
|10000|chain|804800/1177500|1332500/1904900;1369500/1903500;110300/121500|643800/688500;681400/734800;55600/57500|400/500;300/300;500/600|
|10000|tree|503800/513800|632200/993400;691800/732700;53400/54500|400/400;300/300;400/500|300/400;200/300;400/500|
|10000|layered|1671000/2273400|2007900/4465100;1901800/3381000;198800/349200|723900/789000;625100/1005100;65500/68100|300/400;300/300;400/500|
|100000|chain|8727800/9049800|8196700/15533300;7835800/13491600;744000/1505500|3954700/5424300;4027300/5112900;372200/542900|300/400;300/300;800/800|
|100000|tree|11159100/16822900|8583900/13729800;8343000/15304100;795400/1359300|900/3300;700/1300;25900/47700|2300/4100;1200/2800;30500/41200|
|100000|layered|25824400/29878800|31338000/41491000;25641700/32267000;2950200/5967300|14988200/17088500;12170200/14016800;1282400/1791200|600/700;500/500;1500/1700|
Dense wide P50 faster than M in all nine cases (approx 10.10–13.07x); 100K layered 10.62x, middle 11.69x. Dense leaf can regress (100K tree 25.42x slower than S); allocator and bitset initialization contributions not isolated. One run, no whole-core speed claim, no production selection. G.1 complete; G.2 topological order next, then RSS and amortization. Adaptive selection remains a candidate, not implemented.

### OPT-05.G.2 — BENCH-UEGDI-036
Revision 33cbf88, user release run 1 passed, 0 failed, 100 filtered, 8.73s, exit 0; compile 15.67s. Four missing console rows recovered from same output file. Native identity output both paths, CSR maps dense IDs through prebuilt keys, mutable uses registry. Validation outside timer: cardinality, membership, uniqueness, every induced edge ordered. 3 warmups and 21 measured samples per mode/scenario, alternating order. P50/P95 ns; M mutable, D dense.
|N|Shape|Wide M;D|Middle M;D|Leaf M;D|
|---|---|---|---|---|
|1000|chain|201400/258500;25000/42800|94400/144800;12600/20000|700/800;1200/1200|
|1000|tree|208600/277200;20700/58600|800/800;1100/1300|1000/1000;1200/2200|
|1000|layered|467900/864300;37400/85700|243900/248700;21500/21800|800/900;1300/1400|
|10000|chain|3085200/3625700;296000/385500|972500/1836000;101200/175800|1800/2200;5800/6100|
|10000|tree|1964400/2906900;173900/347800|600/700;3300/3300|600/700;3200/3300|
|10000|layered|4364200/4978700;304800/340700|1985900/2356600;154000/158900|600/700;3200/3300|
|100000|chain|43730400/72968300;4116800/6241200|15109200/23914800;2276000/3545700|1500/2300;473100/648000|
|100000|tree|29711600/31248000;2759100/3026500|2200/2500;54000/58100|2400/7100;48900/77900|
|100000|layered|71078100/96815000;4339800/4875400|27371900/37841000;2328400/3768500|1000/1800;32000/376600|
Dense wins all 15 multi-node scenarios at P50 and loses all 12 single-node scenarios. 100K layered wide P50 16.38x, P95 19.86x; 100K chain leaf P50 regression 315.4x. Cause not isolated; full-size degree initialization and allocation are candidates. Leaf fast path, sparse Kahn, reusable/stamped workspace remain proposals, not implemented. One run, prebuilt snapshot, no publication/build cost or whole-core speed claim. G.2 complete; G.3 RSS next.

### OPT-05.G.3 — BENCH-UEGDI-037
User run: 20 independent processes, each 1 passed, 0 failed, 101 filtered; initial PSReadLine rendering exceptions unrelated to Rust; final run complete. Compile 15.50s. Raw CSV bytes: nodes,shape,mode,edges,before,graph,snapshot,result,released,logical CSR payload,result length.
```csv
10000,tree,mutable,9999,13324288,16863232,16863232,16863232,16863232,120004,0
10000,tree,csr,9999,13238272,16543744,17059840,17059840,15777792,120004,0
10000,tree,sparse,9999,13369344,17412096,16928768,17170432,16445440,120004,10000
10000,tree,dense,9999,13275136,17338368,17166336,17154048,16117760,120004,10000
10000,tree,order,9999,13258752,17084416,17068032,17235968,16121856,120004,10000
10000,layered,mutable,39990,13291520,17174528,17174528,17174528,17174528,239968,0
10000,layered,csr,39990,13258752,17010688,17457152,17457152,16056320,239968,0
10000,layered,sparse,39990,13275136,17006592,17448960,17543168,15970304,239968,10000
10000,layered,dense,39990,13242368,16818176,17629184,17362944,15917056,239968,10000
10000,layered,order,39990,13328384,16752640,17260544,17510400,16220160,239968,10000
100000,tree,mutable,99999,13283328,25452544,25452544,25452544,25452544,1200004,0
100000,tree,csr,99999,13312000,25407488,26910720,26910720,17395712,1200004,0
100000,tree,sparse,99999,13258752,25604096,27172864,29478912,17657856,1200004,100000
100000,tree,dense,99999,13238272,25522176,26963968,27611136,17494016,1200004,100000
100000,tree,order,99999,13250560,26341376,27238400,27791360,17461248,1200004,100000
100000,layered,mutable,399990,13242368,29904896,29904896,29904896,29904896,2399968,0
100000,layered,csr,399990,13279232,30224384,32948224,32948224,18755584,2399968,0
100000,layered,sparse,399990,13373440,30400512,32481280,33910784,18653184,2399968,100000
100000,layered,dense,399990,13275136,30318592,32714752,33288192,19046400,2399968,100000
100000,layered,order,399990,13291520,29863936,32886784,33533952,19042304,2399968,100000
```
CSR-only mode within-process snapshot minus graph RSS: 516096,446464,1503232,2723840 bytes respectively. One sample per scenario; negative deltas in other modes demonstrate RSS variability. Result checkpoint excludes already-freed internal workspace, not peak; released checkpoint lacks native identity registry and is not a production replacement. No hard memory cap or concurrent generation measurement established. G.3 complete as checkpoint experiment; G.4 amortization next. Sysinfo 0.33.1 existing dependency, https://docs.rs/sysinfo/0.33.1/sysinfo/ (reference not independently retrieved).

### OPT-05.G.4 — ANALYSIS-UEGDI-038: amortization
Using measured G.1 export and G.1/G.2 P50 times in ns, Q=ceil(B/(M-D)) if M>D, otherwise no finite break-even. Equality is break-even, not strict gain. One export, unchanged graph generation, identical repeated workload; no publication, identity snapshot, contention, mutation or memory cost. This is a model, not an end-to-end benchmark. G.1 and G.2 were separate runs.
|Nodes|Shape|Dense BFS wide|Dense BFS middle|Dense Kahn wide|Dense Kahn middle|
|---|---|---|---|---|---|
|1000|chain|1|2|1|2|
|1000|tree|1|none|1|none|
|1000|layered|1|2|1|2|
|10000|chain|1|2|1|1|
|10000|tree|1|none|1|none|
|10000|layered|1|3|1|1|
|100000|chain|2|3|1|1|
|100000|tree|2|none|1|none|
|100000|layered|1|2|1|2|
For mixed workloads use sum(q_i*(M_i-C_i)) >= B + additional measured overhead; negative savings must count. Leaf-only Dense Kahn never amortizes in measured cases. Sparse BFS and mutable remain candidates; do not infer a reachability threshold from only wide/middle/leaf samples. RSS checkpoints inform feasibility but do not establish peak or concurrent-generation limits. Production policy must require validated generation-bound identity/metadata, budget admission and safe fallback. No new runtime function or policy implemented. G.4 analytical deliverable complete; G complete within experimental scope. H selection next, OPT-06 resource accounting still required before production publication.

### OPT-05.H — DECISION-UEGDI-039: adaptive hybrid graph architecture
Status: selected experimental architecture, not production activation. Evidence: TEST-UEGDI-035, BENCH-UEGDI-035/036/037, ANALYSIS-UEGDI-038.
- Retain native mutable graph as authoritative computational adjacency; immutable CSR is derived, never independently authoritative.
- Retain sparse BFS and dense BFS; dense Kahn for broad induced order, mutable Kahn fallback. No sparse CSR Kahn implementation exists yet.
- No fixed reachability threshold inferred from three sampled roots. Leaf fast path, sparse Kahn and reusable workspace are candidates requiring independent correctness and performance tests before adoption.
- Snapshot must bind registry, kind metadata and adjacency to the same validated generation; never use a dense ID across generations. Publication candidate ArcSwap, existing dependency; readers retain a consistent generation. Stale snapshots cannot satisfy current-generation invalidation requests.
- Admission must account for mutable graph, new and retained snapshots, build scratch, concurrent workspaces, result conversion, allocator overhead and resource headroom. Logical payload is not RSS or a hard process cap. On denied allocation/publication use validated mutable path or explicit resource error; never silently omit affected nodes.
- Snapshot construction requires positive expected amortized benefit and resource admission. No universal latency improvement claim. No production threshold or runtime wiring introduced by this decision.
- Future Django Evidence Graph settings/telemetry: selected engine, selection reason, generation, build latency, traversal/order latency, logical bytes, observed RSS, active/retained snapshots, workspace reservations, admission denials and fallback counts. Rust owns execution and admission; Django exposes authorized settings and observations.
- OPT-05 experimental scope complete. OPT-06 resource accounting is the next implementation gate; OPT-07 selection calibration, OPT-08 verified cleanup, OPT-09 final scientific validation remain. Do not remove mutable or experimental engines before dependency and benchmark review.

### OPT-06.A — resource accounting audit
Reviewed numeric_graph.rs, registry_contract.rs, csr_storage.rs, csr_traversal.rs, csr_dense_workspace.rs, kernel/mod.rs and scheduler/admission.rs on main.
Current graph payload budget counts identity payload and edge IDs; MemoryReport exposes adjacency, map/vector, edge slots and rank capacities but not allocator bytes. Registry failure can change capacity without logical mutation. CSR checks offsets/targets logical bytes before fallible reserve. Sparse traversal limits discovered nodes, not bytes. Dense BFS checks bitset plus queue; dense Kahn conservatively adds degree array and output. Mutable order uses HashMap/VecDeque and infallible allocation paths. Existing scheduler Admission counts chat requests (limit 1), not weighted bytes; RAII and atomic try_update already present. No shared graph byte admission or generation lifetime accounting established by these modules.
Plan: B checked logical/capacity accounting with explicit units and no double-counted identity payload; C checked workspace estimates and output lifetime; D/E weighted atomic reservation and non-cloneable RAII ownership (single implementation with concurrency tests); F generation-bound leases, retained readers and build overlap; G contention, overflow, denial, unwind and release tests; H measured overhead; I docs and validation. Hash-table usable capacity is not allocated bucket count; RSS checkpoints not hard caps. Unknown allocation overhead must remain explicit; no claim of process RAM guarantee. Preserve existing chat admission; integrate graph accounting only after validation and resource governor contract review. Future authorized Django settings/status expose budget, reserved bytes, category estimates, observed RSS, denials and generation counts. No production code changed in A. Reference candidates Rust atomic try_update https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html , Vec https://doc.rust-lang.org/std/vec/struct.Vec.html , HashMap https://doc.rust-lang.org/std/collections/struct.HashMap.html (not independently retrieved).

### OPT-06.B/C validation — TEST-UEGDI-040
FN-057 native graph logical payload, vector capacity bytes and hash slot proxy (not additive to logical payload); FN-058 CSR logical payload; FN-059 dense BFS workspace; FN-060 dense Kahn phase maximum and conservative admission. Revision 59676f7. User Windows GNU all-target check 3.56s exit 0 (21 main warnings, 2 benchmark, 1 benchmark test); release compile 13.04s, evidence suite 67 passed, 0 failed, 10 ignored, 27 filtered, 0.59s, exit 0. Existing exact budget boundaries and native accounting passed. Workspace test name not visible in pasted console, suite totals support success but no separate named execution claim. B/C validated within dense logical accounting scope; sparse/mutable workspace, actual allocator overhead and output leases remain pending. No production activation.

### OPT-06.D–G — TEST-UEGDI-041 validation
Revision c03930f: Windows GNU all-target check 19.21s exit 0; release compile 18.35s; 77 passed, 0 failed, 10 ignored, 27 filtered, 0.64s, exit 0. FN-061–063 validated within experimental reservation scope. Console line 390 garbled; no separate named success claim for missing lines. Not a hard RSS cap, exhaustive concurrency proof or production publication. H overhead benchmark next.

### OPT-06.H.1 — BENCH-UEGDI-042 partial report
User release compile 12.67s; benchmark 1 passed, 0 failed, 114 filtered, 5.24s, exit 0. 28/30 CSV rows received; 16-thread deny pair missing. Code schedules 37.2M measured attempts plus warmups. Batch P50 lower median (index 4 of 10), P95 maximum (index 9). Raw received rows: threads,scenario,engine,attempts,p50_ns,p95_ns,accepted_total,denied_total.
```csv
1,accept,atomic,20000,415300,475000,200000,0
1,accept,mutex,20000,687000,787100,200000,0
1,deny,atomic,20000,167900,221300,0,200000
1,deny,mutex,20000,289500,356600,0,200000
1,mixed,atomic,20000,405500,588800,200000,0
1,mixed,mutex,20000,768000,1087800,200000,0
2,accept,atomic,40000,3703600,6079900,400000,0
2,accept,mutex,40000,5334100,33114000,400000,0
2,deny,atomic,40000,1312900,2219100,0,400000
2,deny,mutex,40000,2066900,2965600,0,400000
2,mixed,atomic,40000,2037700,2930200,237751,162249
2,mixed,mutex,40000,4117500,4893900,254256,145744
4,accept,atomic,80000,9265700,11588700,800000,0
4,accept,mutex,80000,16229400,17101900,800000,0
4,deny,atomic,80000,4126000,5110700,0,800000
4,deny,mutex,80000,6273800,6761300,0,800000
4,mixed,atomic,80000,4411600,5068800,268537,531463
4,mixed,mutex,80000,9423200,10208800,276704,523296
8,accept,atomic,160000,22386000,25898400,1600000,0
8,accept,mutex,160000,33612000,34444500,1600000,0
8,deny,atomic,160000,14789200,17003600,0,1600000
8,deny,mutex,160000,12987100,13654100,0,1600000
8,mixed,atomic,160000,12708800,15008400,386428,1213572
8,mixed,mutex,160000,17044600,17337000,297583,1302417
16,accept,atomic,320000,38946100,53775900,3200000,0
16,accept,mutex,320000,67888300,708528000,3200000,0
16,mixed,atomic,320000,23177800,29947900,797980,2402020
16,mixed,mutex,320000,31659900,36104000,386834,2813166
```
Atomic lower P50 in 13/14 available pairs; 8-thread deny regression 13.88% relative to mutex. Cause not isolated. Mixed acceptance counts differ, so not equal successful work. One run, batch timings include barrier/scheduling, not individual latency. No generation overhead measured yet. H remains open; recover missing pair or record separate complete rerun.

### BENCH-UEGDI-042 second run
Cached build 0.32s; 1 passed, 0 failed, 114 filtered, 5.12s. All 30 timing rows received; 16-thread accept mutex counts omitted in console, not reconstructed. Raw rows:
```csv
1,accept,atomic,20000,404500,696700,200000,0
1,accept,mutex,20000,694400,854500,200000,0
1,deny,atomic,20000,163300,175400,0,200000
1,deny,mutex,20000,278700,585300,0,200000
1,mixed,atomic,20000,398500,478100,200000,0
1,mixed,mutex,20000,698300,966700,200000,0
2,accept,atomic,40000,3637200,4967600,400000,0
2,accept,mutex,40000,6746700,7116400,400000,0
2,deny,atomic,40000,1564100,2451800,0,400000
2,deny,mutex,40000,1842300,2755600,0,400000
2,mixed,atomic,40000,2113500,2743100,227152,172848
2,mixed,mutex,40000,4629500,5390500,240062,159938
4,accept,atomic,80000,8376300,10225600,800000,0
4,accept,mutex,80000,15967100,17529500,800000,0
4,deny,atomic,80000,4634400,9660100,0,800000
4,deny,mutex,80000,6266300,7070300,0,800000
4,mixed,atomic,80000,4336200,5380300,262166,537834
4,mixed,mutex,80000,9710200,10136600,272631,527369
8,accept,atomic,160000,22490700,26354500,1600000,0
8,accept,mutex,160000,33462100,37176000,1600000,0
8,deny,atomic,160000,12298700,16124100,0,1600000
8,deny,mutex,160000,13240400,13786100,0,1600000
8,mixed,atomic,160000,11224300,13392600,440934,1159066
8,mixed,mutex,160000,17278800,17872500,280471,1319529
16,accept,atomic,320000,43376200,52999700,3200000,0
16,accept,mutex,320000,67594300,70466600
16,deny,atomic,320000,24853100,33289700,0,3200000
16,deny,mutex,320000,26488900,31413700,0,3200000
16,mixed,atomic,320000,21380800,26348300,940368,2259632
16,mixed,mutex,320000,32145700,35726700,379221,2820779
```
Atomic wins 15/15 P50, 12/15 P95 (deny at 4/8/16 threads loses). Across separate runs 28/29 available P50 pairs favor atomic. Retain experimental atomic ledger; no universal superiority, mixed unequal successful work, no individual latency inference. No rerun needed for timing analysis. H.1 complete; H.2 generation accounting overhead remains.

### OPT-06.H.2 — BENCH-UEGDI-043 partial report
Revision f8b2046; release compile 12.24s; 1 passed, 0 failed, 115 filtered, 0.89s, exit 0. Four of eight rows visible:
```csv
retained,engine,iterations,p50_batch_ns,p95_batch_ns
0,accounted,20000,3701800,4029500
8,accounted,20000,4734800,10872500
64,plain,20000,4173500,7826600
64,accounted,20000,4613400,6804300
```
64 retained: accounted P50 overhead 10.54%, batch-normalized difference 21.99 ns/cycle; P95 13.06% lower, not proof of general tail improvement. Missing 0/plain, 1/plain, 1/accounted, 8/plain. Single-thread synthetic u64 lifecycle, not graph construction or concurrent reader throughput. H.2 remains open pending complete output; capture separate rerun to file rather than merge samples.

### BENCH-UEGDI-043 second run (partial console)
Cached build 0.29s; 1 passed, 0 failed, 115 filtered, 0.72s, exit 0. PowerShell stderr wrapper is not a Rust test failure. Visible rows:
```csv
1,accounted,20000,3585600,3991600
8,plain,20000,3455800,4267000
8,accounted,20000,3604800,4043400
64,plain,20000,3854000,4241300
64,accounted,20000,4076800,4442000
```
P50 overhead 8 retained: 4.31%, 7.45 ns/cycle; 64 retained: 5.78%, 11.14 ns/cycle. Missing both zero-retained rows and one-retained plain row. Keep runs separate. Request existing raw file attachment, not another rerun. H.2 remains open.

### BENCH-UEGDI-043 — complete second-run source file
Original generation_benchmark_result.txt confirms all eight rows; same second run, not a third run. Cached build 0.29s; 1 passed, 0 failed, 115 filtered, 0.72s; exit 0 reported previously.
```csv
retained,engine,iterations,p50_batch_ns,p95_batch_ns
0,plain,20000,3584700,4092200
0,accounted,20000,3762100,4101000
1,plain,20000,3209000,3781800
1,accounted,20000,3585600,3991600
8,plain,20000,3455800,4267000
8,accounted,20000,3604800,4043400
64,plain,20000,3854000,4241300
64,accounted,20000,4076800,4442000
```
P50 overhead 4.95%, 11.74%, 4.31%, 5.78%; normalized differences 8.87,18.83,7.45,11.14 ns/cycle. P95 improves only at retain=8. Retain experimental generation RAII accounting. Synthetic single-thread lifecycle only; not individual latency, concurrent reader throughput, graph construction or hard RAM accounting. H.2 complete; OPT-06.I final scientific validation next.

### OPT-06.I — DECISION-UEGDI-044 / final validation gate
Source review at e1caf8a: memory_accounting.rs, workspace_accounting.rs, resource_ledger.rs, generation_accounting.rs, evidence/mod.rs. All accounting prototypes remain cfg(test). No production settings or dependency changes.
| Function | Contract | Evidence |
|---|---|---|
| FN-UEGDI-057 | Native logical bytes and separate capacity proxies | TEST-040 |
| FN-UEGDI-058 | Checked CSR array payload | TEST-040 |
| FN-UEGDI-059 | Dense BFS logical workspace | TEST-040 |
| FN-UEGDI-060 | Dense Kahn phase peak and conservative admission | TEST-040 |
| FN-UEGDI-061 | Checked atomic weighted admission | TEST-041, BENCH-042 |
| FN-UEGDI-062 | Owned non-cloneable RAII lease | TEST-041, BENCH-042 |
| FN-UEGDI-063 | Reserve before build; payload drops before lease | TEST-041, BENCH-043 |
Technology registry entries (local identifiers): TECH-UEGDI-006 AtomicUsize checked try_update / AcqRel; TECH-UEGDI-007 Arc and Drop owned lifetime; TECH-UEGDI-008 ArcSwap existing dependency, experimental publication; TECH-UEGDI-009 checked size arithmetic. Official reference links for verification (not independently retrieved): https://doc.rust-lang.org/std/sync/atomic/struct.AtomicUsize.html ; https://doc.rust-lang.org/std/sync/struct.Arc.html ; https://doc.rust-lang.org/reference/destructors.html ; https://docs.rs/arc-swap/ ; https://doc.rust-lang.org/std/primitive.usize.html .
Rules (proposed integration gates, not claims of enforcement): RULE-UEGDI-017 distinguish logical payload, capacity proxy, actual allocation and RSS; do not sum overlapping metrics. RULE-UEGDI-018 reserve before allocation, checked arithmetic, reject on insufficient budget; all live generations and concurrent workspace share a ledger. RULE-UEGDI-019 lease must follow actual owned payload and retained outputs; no unaccounted clone/escape, builder scratch or independent shared allocation. RULE-UEGDI-020 validate identity/kinds/adjacency/version together before publication, prevent stale writer replacement, retain old generation on failed build. RULE-UEGDI-021 report denial and resource metrics without treating them as coherent multi-counter snapshots; no hard RSS claim.
Known gaps: generic builder trusts caller estimate, Arc allocation itself not fallible here, zero-byte leases allowed, leaked/forgotten leases retain accounting, panic-abort not recoverable, sparse/mutable scratch and allocator overhead unaccounted, no actual generation identity binding or monotonic publication, no shared production ledger. Future integration must account mutable graph, old/new snapshots, metadata, conversion, scratch, output leases and headroom. Admin settings must expose budget, reserved bytes, denials, generation count, RSS separately, and validation state; not expose a nonfunctional control now. Benchmark 042 favors atomic P50 28/29 available pairs, denial contention tails vary. Benchmark 043 complete second run adds 7.45–18.83 ns per batch-normalized synthetic cycle. No production SLA inferred.
Final gate TEST-UEGDI-044 pending: current main all-target check and release evidence suite, expected 77 passed, 0 failed, 12 ignored, 27 filtered if unchanged. No benchmark rerun required. On success close OPT-06 experimental scope only; OPT-07 selection calibration next. Production integration gates remain mandatory.

### TEST-UEGDI-044 — final command status
User console at revision 5e1e5bd confirms fast-forward, all-target check 1.19s exit 0, release evidence test command exit 0 with output redirected to opt06_final_validation.txt. Detailed test counts not present in uploaded console transcript; expected counts not yet independently confirmed. Request existing redirected file, no rerun. Final closure pending detailed report. Existing dead-code warnings are not evidence that experimental components can safely be deleted.

### TEST-UEGDI-044 — complete final report and closure
Original opt06_final_validation.txt confirms revision 5e1e5bd final evidence suite: cached release build 0.31s; 89 selected, 77 passed, 0 failed, 12 ignored, 27 filtered, 0.55s; exit 0 from preceding console. All-target check 1.19s exit 0. Named resource, generation, workspace and independent closure tests passed. OPT-06 A–I closed in experimental scope. Production integration gates in DECISION-UEGDI-044 remain open; no hard RSS cap or production publication claim. OPT-07 adaptive selection calibration may begin. No further OPT-06 rerun required.

### OPT-07.A — AUDIT-UEGDI-045
Reviewed current csr_storage.rs, csr_traversal.rs, csr_dense_workspace.rs, workspace_accounting.rs, numeric_graph.rs and evidence/mod.rs. Mutable affected returns owned-key set; mutable impact_order returns owned-key vector. Sparse CSR affected returns bounded traversal, no sparse topological order implementation. Dense CSR supports affected and induced Kahn order with checked logical admission. CSR neighbors exposes root out-degree without traversal; node_count and edge_count available. CSR is experimental and generation binding not yet operational. Mutable and sparse scratch do not have equivalent byte admission. Do not present them as budget-safe fallback.
Prior BENCH-035/036 show wide dense wins, single-node dense losses; BENCH-037 RSS checkpoints are not peak allocation. BENCH-042/043 measure ledger and synthetic generation overhead, not end-to-end selector latency. Existing graph shapes and root positions are insufficient to establish a universal threshold. Root out-degree alone cannot distinguish a long chain from a short branch. Avoid full reachability traversal solely to choose a traversal algorithm.
B next: cheap generation-scoped features (node/edge count, root degree, visit limit, operation type), optional bounded probe only if separately budgeted and benchmarked. C: calibrated cost estimates with uncertainty and out-of-distribution handling. D/E: operation-compatible candidates, freshness and resource eligibility before ranking; explicit denial when no admissible path. F/H: separate calibration and held-out graph families, matched result representation and timing boundaries, selector overhead and regret versus measured eligible alternatives. G: independent closure and topological validity, error/limit equivalence; no partial result on denial. No production routing, fixed thresholds or new dependencies introduced in A. Audit complete; B next, no new executable test needed for documentation-only change.

### TEST-UEGDI-046 — OPT-07.B–E grouped validation
Revision acaa7c1: all-target check 2.54s exit 0; release compile 11.33s; 98 selected, 86 passed, 0 failed, 12 ignored, 27 filtered, 0.64s, exit 0. All nine new tests passed: FN-064 graph_features (2), FN-065 execution_cost (2), FN-066 execution_selector (3), FN-067 execution_admission (2). B–E validated in experimental scope only. Cost intervals are model scores, not statistical confidence; coefficients remain uncalibrated. Admission covers dense logical workspace only, not actual execution, retained outputs or generation freshness. No production routing or hard RSS claim. F calibration next; no rerun required.

### BENCH-UEGDI-047 — Affected calibration dataset and preliminary analysis
User report: 135/135 rows, 81 train (chain/tree/layered), 54 holdout (star/forest), 45 scenarios, 2835 measured traversals, release compile 12.09s, benchmark 1.45s, 1 passed, 0 failed, 125 filtered. Offline exploratory SciPy NNLS minimizes sum squared relative P50 errors using columns [1,nodes,reached,reachable_edges], each row divided by observed P50; round fitted coefficients to nearest integer. Mutable [212,0,35,23], sparse [151,0,49,15], dense [183,0,3,2]. Train/holdout oracle-work MAPE percentages respectively 11.93/16.03, 2.03/9.57, 13.06/21.00. Structural score interval coverage train/holdout counts 12/27 and 6/18, 23/27 and 15/18, 13/27 and 6/18 respectively. Not latency guarantees; no production coefficients accepted. Holdout now inspected, so future tuning requires fresh independent families. Offline analysis tooling only, no Python runtime dependency. ImpactOrder calibration outstanding; selector regret and overhead outstanding. F remains open. Do not rerun same benchmark merely to recover data.


## TEST-UEGDI-048 — OPT-07.F.5 grouped validation

User-supplied opt07_f5_validation.txt: release compilation 25.68 s; 108 tests in scope, 95 passed, 0 failed, 13 ignored, 27 filtered out, execution 0.66 s. Nine new tests passed: residual calibration (2), calibration domain (2), calibrated selector (2), unified feature validation (1), selection evaluation (2). Expected caught unwind diagnostics did not fail tests. PowerShell NativeCommandError wraps cargo stderr; separate process exit code was not supplied. Source revision not independently recorded in log.

FN-068/069 empirical additive interval envelope (d9105be); FN-070 marginal feature domain (9660248); FN-071 calibrated profile and strict dominance (20433b4); FN-073 shared necessary feature validation including root in visit cap (0132830, ce79590, 2e6c459, d52796f, 0de1a6b); FN-072 measured P50 absolute regret and eligible-request coverage (de60c23, 540e9fc). All experimental test-only. No production coefficients, statistical coverage guarantee, topology OOD proof, hardware/version binding, or execution admission integration. Relative regret aggregation, fresh held-out evaluation, ImpactOrder calibration, selector overhead and generation-bound lease remain outstanding. F.5 unit validation accepted; F.6 empirical validation next. No production routing or settings changed.


## OPT-07.F.6.1 — Offline calibration protocol (implementation pending Rust replay)

BENCH-UEGDI-047 original train P50 projection: 27 matched scenarios, 81 measurements, chain/tree/layered only; no holdout rows. CSV bench047_train_p50.csv (08f1311). Columns preserve graph features, actual work, and three engine P50 values; P95 intentionally omitted from this projection. Offline module f087c23, registration 96247e7. No new dependency. Integer coordinate descent on sum of squared residuals weighted by floor(1e9/P50)^2; fixed prior rounded NNLS seeds, fixed coordinate order, nearest nonnegative integer with upward ties, maximum 10000 sweeps, coefficient cap 1e9, checked weighted sums. Stop on unchanged sweep, otherwise error. Local coordinate optimum only; no global optimality claim. Actual reached/scanned used only in fitting. Profile::fit uses structural features and measured P50 to build engine-specific domain and residual envelope. Independent Python integer replay of original training data yielded Mutable [233,0,36,23], below 69 above 600493 ns; Sparse [151,0,49,15], below 0 above 196312 ns; Dense [214,0,3,2], below 17 above 12348 ns. These are training-only experimental coefficients, not production settings. Rust replay not executed here. Command: cargo test --locked --release --target x86_64-pc-windows-gnu --bin madar-model-core replay_bench047_training_profiles -- --nocapture. Training coverage by construction is not statistical validation. No other F.6 substage undertaken.


## TEST-UEGDI-049 — F.6.1 replay validation

User console confirms fast-forward to 7371da4, release compilation 23.93 s, replay_bench047_training_profiles: 1 passed, 0 failed, 135 filtered, reported 0.00 s. Mutable [233,0,36,23] residual below/above 69/600493; Sparse [151,0,49,15] 0/196312; Dense [214,0,3,2] 17/12348; 27 samples each. Original uploaded BENCH-047 UTF-16 log training rows re-extracted and visually compared with the committed projection: all 27 matched scenarios agree. Training replay accepted, not independent predictive validation. No separate exit code supplied; no production coefficients accepted. F.6.1 only; subsequent substages not started.


## BENCH-UEGDI-050 — OPT-07.F.6.2 independent topology evaluation

Protocol frozen before measurement. New test-only independent_calibration_benchmark.rs (b57d7ef), registration f1ead70. Four fresh synthetic families serial diamond, comb, two-wide complete bipartite layers, stride-17 skip DAG; sizes 512/1024/8192/32768/65536, roots 0/n/4/n/2/n-1, 80 scenarios. 3 warmups and 21 measured traversals per engine per scenario, rotating order, 5040 measured and 720 warmups. Same Vec<NodeId> output, timer excludes output destruction and correctness checks, independent forward closure on original adjacency. Frozen F6.1 coefficients and reconstructed Profile::fit from training CSV; assert envelope constants. Full calibrated selector compared with identical interval ranking, plus counterfactual removal of Mutable upper residual only and removal of all residuals; identical domain and matched P50 measurements. No fitting on new families. Report all scenario timings, decisions, selected-only absolute regret, coverage, optimal counts, in-domain interval hits. Relative regret derivable from printed best/selected times. All engines experimentally eligible for matched successful traversal, not production admission. OOD abstentions included in eligible-request coverage; separate domain count. No causal claim about real-world workload or statistical independence; no production changes. Benchmark not yet run. Command: cargo test --locked --release --target x86_64-pc-windows-gnu --bin madar-model-core benchmark_independent_calibration -- --ignored --nocapture. Only F.6.2 undertaken.


### BENCH-UEGDI-050 — measured results
User log opt07_f62_independent.txt: all 80 scenarios, release compile 27.81 s, benchmark 15.21 s, 1 passed, 0 failed, 136 filtered. Separate exit code and revision not supplied. Full and Mutable-upper-only ablation both 0/80 selected, 80 uncertain; regret undefined. No-envelope 12/80 selected (12/48 in domain), all Sparse leaf choices, all measured optimal (ties allowed), zero regret. Domain 48/80. In-domain interval hits Mutable 39/48, Sparse 34/48, Dense 39/48; all misses above upper bound (9/14/9). Dense fastest P50 in all 60 non-leaf scenarios (36 in-domain), speedup over fastest other engine 11.17–18.53x overall. Mutable upper ablation changes zero decisions; cannot attribute zero coverage to that residual alone. Structural bounds overlap for non-leaf cases even without envelopes; full envelopes also prevent leaf decisions. Benchmark passes, predictive selection acceptance fails; no production deployment, no refitting, no subsequent substage started. Results are synthetic workload observations, not production admission or statistical guarantees.


## OPT-07.F.6-R1 — Micro-Probe & Resume Prototype

Experimental Affected only, module micro_probe_resume.rs (73a742f), cfg(test) registration (63e169b). Fixed 32 NodeId buffer, 128 edge inspection cap, BFS cursor and row offset. Inline completion, otherwise resume from saved cursor (boundary edge rechecked on node overflow). Dense bitset or growing open-address sparse table with logical payload reservations, old/new table overlap accounted, full visit-cap queue reserved in both heap routes; output retains queue/dense admission lease. Probe stack and allocator overhead not ledger-accounted. Same borrowed CSR throughout execution, no generation/identity publication proof or output freshness contract. Frozen heuristic: Dense if nodes<=65536 and (discovered==32 or scanned>=2*discovered), otherwise Sparse; no learning, no automatic fallback on budget denial, no optimality claim. Local ratio is not true graph density. Boundary test and ignored benchmark on copied BENCH-050 generator, 80 scenarios, five modes adaptive/forced sparse resume/forced dense resume/original sparse/original dense, 3 warmups 21 measured per mode, rotating order, P50/P95, BFS equality against original sparse. Baselines exclude ledger admission, timings exclude output destruction; forced routes still return inline on completion. No production routing, no new dependency, no ImpactOrder changes. Reused evaluation scenarios are exploratory, not a fresh independent holdout. No compilation or measured results yet. Sparse queue reservation scales with visit cap, and sparse table collision behavior and logical accounting require further validation. No claim of self-learning or full resource/generation integration.


### BENCH-UEGDI-051 — F6-R1 measured prototype
User opt07_micro_probe.txt contains 80/80 rows, cached release finish 0.50 s, benchmark 5.00 s, 1 passed, 0 failed, 138 filtered. No separate boundary-test output, exit code or revision supplied. Adaptive completes 80/80 under benchmark budget, Inline 20 (all single-node), Dense 60, Sparse 0. Inline P50 100 ns each, 3–5x faster than best original P50, wins all 20 P50/P95. Dense adaptive loses all 60 P50/P95 versus fastest original; P50 ratio min/median/max 1.83043/2.57233/3.00503, P95 1.37179/2.54443/6.25. Positive P50 regret relative to best original sum 9464400 ns, max 714700 ns; this is sum of scenario medians, not total runtime. Adaptive P50 beats or ties forced sparse resume all 60 large cases. No evidence of adaptive sparse selection or 2–32-node inline latency. No causal profiling; shared per-edge dispatch is a hypothesis, not demonstrated bottleneck. Baseline lacks ledger admission, correctness comparison uses original sparse, no independent new holdout. Prototype benchmark passes, performance acceptance fails; no production changes or F6.3. Recommend inspect specialized dense loop and matched admission baselines before deciding resume vs restart; no implementation authorized by this log alone.


### F6-R1 — Specialized Hot-Loop Execution
FN-UEGDI-074 resume_dense (4ed05c3) validates prefix bounds, IDs, uniqueness, row offset and logical budget; caller must guarantee valid BFS prefix on same CSR and hold lease. Restores bitset/queue, finishes partial row once, then calls private finish_dense shared with FN055 affected_dense; original hot-loop body retained. FN-UEGDI-075 resume_sparse (d8a9834) uses dedicated table loop; engine match outside traversal. No production changes; both modules cfg(test). No change to heuristic, budget policy, benchmark scenarios or timing boundaries. Rerun existing micro_probe_boundaries, dense workspace tests and BENCH051; compare forced Dense Resume P50/P95 against original Dense and historical run, report all 60 non-inline ratios, target near 1.0x not guaranteed. Shared refactor can also affect baseline compiler optimization; no assembly/profiling evidence yet. Original baseline still lacks ledger admission; no causal isolation of branch cost. No compile or benchmark result yet; no F6.3.


### BENCH-UEGDI-051 — specialized hot-loop rerun
User opt07_micro_probe_specialized.txt: 80 rows, cached release 0.56 s, benchmark 7.00 s, 1 passed, 0 failed, 138 filtered. Adaptive Inline 20, Dense 60, Sparse 0; all completed. Non-inline adaptive/original Dense P50 min/median/max 0.748883/1.021442/1.371429; P95 0.618135/1.054555/1.876703. Forced Dense resume P50 0.675914/1.066271/1.371429, P95 0.652180/1.040360/1.719298; <=1.0 ratios 13/60 and 22/60, <=1.1 ratios 33/60 and 35/60. Forced P50 median by size 512/1024/8192/32768/65536: 1.215772/1.116019/1.023210/0.990550/1.029013. Adaptive positive regret sum versus best original P50 55100 ns, max 13900 ns, versus prior 9464400/714700 ns; sum reduction 99.4178%. Inline P50 wins all 20, 2–5.5x versus best original. Median near-parity target met on reused workload, not every scenario. Baseline refactored too; unmatched admission, run variability, no causal profiling, no separate boundary-test results, revision or exit code in supplied log. No learned selector or production acceptance; no F6.3. No executable changes in this result-recording step.


## OPT-07.F.6.3 — Adaptive ImpactOrder Prototype
Test-only commits f5c209d shared FN-UEGDI-076 finish_impact_order, 69d3ac1 shared bounded probe extraction, 1ffa7c0 adaptive_impact_order.rs, ac93852 registration. FN-UEGDI-077 stack FIFO Kahn uses complete BFS prefix, local linear ID lookup, checked u8 degrees and fixed 32-node output queue; 288 bytes raw arrays excluding metadata/frame. FN-UEGDI-078 validates root/visit cap, leaf returns inline without ledger or heap, complete probe uses stack Kahn, incomplete probe reserves full dense_order_memory admission before resume_dense and shared Kahn; lease retained with output. Edge cap 128 may promote <=32 reachable nodes. Same borrowed CSR, no production generation freshness proof. Logical heap accounting only; stack not ledger-accounted. Dense promotion not proven optimal for small components in large graphs. No new dependencies or production changes.
BENCH-UEGDI-052 proposed protocol: 99 scenarios (N=1024/10000/100000; R=1/2/4/8/16/31/32/33/64/128/N; chain/tree/skip2), adaptive versus accounted dense and original dense, 3 warmups/21 measurements per mode, rotating order, 6237 measured traversals, 891 warmups. P50/P95, route, exact FIFO equality and independent DFS closure/rank validation outside timing. Timer excludes output destruction; accounted baseline retains full lease until output dropped. Contract tests include cycles in both paths, external incoming edge, edge cap, budget denial, visit limit and unknown root. No mutable baseline or measured allocation counts; no compile/run evidence yet. F6.4 not started.


### BENCH-UEGDI-052 — measured results
User opt07_f63_impact_order.txt: 99/99 rows, cached release 0.47 s, benchmark 2.08 s, 1 passed, 0 failed, 140 filtered. Benchmark calls contract tests before timing. Routes Leaf 9, Stack 54, Dense 36; all complete. Leaf versus original Dense P50 wins 9/9, speedup min/median/max 11/31/2869.5; P95 wins 9/9. Stack versus original Dense P50 wins 52/54, P95 wins 53/54, median speedup 14 and 11.3333 respectively. Stack versus accounted Dense wins 52/54 for both quantiles; two P50 losses at N=1024 R=31/32 skip2, ratios 1.411765/1.388889. Dense adaptive/accounted ratios P50 min/median/max 0.514208/1.044601/1.611111, P95 0.700884/1.045725/1.725; P50 median by N=1024/10000/100000 1.305901/1.019611/0.984199. Dense P50 wins 8/36 against accounted, P95 13/36. Near parity in median only. Large timing discontinuities and 100ns quantization limit speedup generalization; no allocator instrumentation, mutable baseline, repeated independent runs, production generation proof, separate full evidence test log, revision or exit code supplied. Preserve experimental prototype; no production acceptance or F6.4. No executable changes in this result-recording step.


## OPT-07.F.6.4 — BENCH-UEGDI-053
Commits 985ab00, ada6afc expose test-only existing adaptive APIs; FN-UEGDI-079 accounted_sparse starts at root without probe, reuses existing accounted table/queue. cec9083 fresh_holdout_benchmark.rs; 62dd174 registration. No policy or production changes. Four new generators: divisibility multi-parent, seeded recursive multi-parent, asymmetric seven-node fan-out/fan-in blocks, twelve-node dense communities. N=1537/12289/49157/98317, R=1/3/11/27/35/97/N, reversed IDs, disconnected background with external incoming dependency. 112 fixtures, 224 operation scenarios, distinct N from BENCH047/050/052; local motifs and leaf cases necessarily overlap, not statistical independence or real workload. Frozen deterministic seed. Affected compares accounted dense and accounted sparse restart; ImpactOrder compares accounted dense only. Mutable and original HashSet sparse excluded because no equivalent accounting. Shared ledger per scenario, ample logical budget N*128+4096, full lease retained through result lifetime; sparse table growth accounted. Three warmups and 21 measured per mode, rotating; 11760 measured and 1680 warmup attempts. Timer includes admission and algorithm, excludes result destruction, validation and route formatting. Independent DFS closure from original adjacency, rank validation and exact reference FIFO equality. Coverage=all attempts successful scenarios /112 per operation; incorrect output fails test; failed adaptive scenarios excluded from regret but logged. Heap-free ratio=successful inline/leaf/stack route count / all scenarios (also conditional on covered), inferred from source path, not allocator instrumentation. P50/P95 per scenario indices 10/19 of 21 sorted samples; reference minimum separately per quantile; positive regret=max(0,adaptive-best), sum/max/wins, ratio median (upper middle) and max, zero denominator omitted and count reported. No measured results yet; no tight-budget coverage claim, no production acceptance, no F6.5.


### BENCH-UEGDI-053 — measured F.6.4 results
User opt07_f64_fresh_holdout(1).txt: release compile 30.61s, benchmark 6.86s, 1 passed, 0 failed, 141 filtered, all 224 rows. Compile fix 46fcf6a sorts NodeId by index. Affected 112/112 covered, Inline 60, Dense 39, Sparse 13; ImpactOrder 112/112 covered, Leaf 16, Stack 44, Dense 52. Both heap-free path ratio 60/112=53.57%. Affected P50/P95 wins including ties 56/63, upper-middle ratios 1.002729754/0.833333333, maxima 5.038328899/5.386210685, positive regret sums 22558000/41206200 ns, maxima 6997500/15329100 ns. ImpactOrder wins 68/76, ratios 0.631578947/0.370370370, maxima 1.405405405/6.357734807, regret sums 151700/1233300 ns, maxima 100100/387900 ns. Affected regret by Inline 500/800, Dense 126200/195100, Sparse 22431300/41010300 ns. All 13 Sparse selections at N=98317; all lose P50 to fastest accounted reference. Four full-closure cases dominate regret (22417300/40999400 ns). Frozen N<=65536 heuristic is a demonstrated generalization limitation; no retuning on this holdout. ImpactOrder inline routes zero positive regret; dense tail outlier N=98317 R=35 family0 P95 460300 vs 72400 ns. Timing variability, synthetic workload, ample logical budget, no allocator instrumentation or separate revision/exit code/full regression log. Correctness passes, performance acceptance not established for Affected. Preserve results, no executable changes, no F6.5; any selector revision requires separate approval and new holdout.

### OPT-07.F.6.4-R1 — Resource-Aware & Policy-Driven Selection
Approved experimental Affected-only scope; no production integration or F.6.5. Commits 497ee74 and d1d40d5. SelectionPolicy exposes dense byte/node ceilings and minimum discovered/scanned probe features. Default permits Dense after any incomplete probe if atomic dense_bfs_memory admission succeeds; otherwise accounted Sparse resumes the same probe. Forced benchmark routes remain strict. No online fitting or Deputy mutation is enabled. Ledger tracks logical admitted bytes, not RSS. BENCH-054 freezes both policies before evaluation: five sizes (2053,24593,73727,147457,262147), four new generators (mixed offsets, periodic hubs, bit-clearing lattice, variable funnel), six closure sizes, 120 paired scenarios; 3 warmups and 21 measured samples, rotating mode order. Old gate reproduced as benchmark-only policy. Compare positive P50 regret sums against minimum accounted Dense/Sparse P50. Validate exact FIFO result and independent closure membership, lease release, exact-budget admission, denial fallback, policy ceiling, and occupied ledger. Synthetic families are not proof of workload independence; no fit on holdout. Default unlimited policy ceilings are experimental, not a production recommendation. Actual compilation and Windows timing pending; no measured improvement claimed. Rust std only, no dependency changes.

#### BENCH-UEGDI-054 — measured R1 result
User-supplied Windows release log opt07_f64_r1.txt: 120 scenarios, 1 passed, 0 failed, 143 filtered, 18.67 s. Recomputed old/new positive P50 regret sums 219764700/3524500 ns; reduction 98.39623925043468%, absolute 216240200 ns. By N (old/new ns): 2053 30800/16600; 24593 307500/217300; 73727 30534700/610100; 147457 61155300/1581100; 262147 127736400/1099400. Routes: 40 Inline unchanged, 32 Dense unchanged, 48 Sparse->Dense (32 faster,16 slower). All scenarios: 47 faster,23 slower,50 equal. Full closure sums 219093100/3368000; reached=33 sums 15600/46300; worst changed-route slowdown 12200/2100=5.81x (family 1,N=147457,R=33). Same-route timing differences cannot be attributed to selection. Regret reduction is not total speedup. Generous benchmark ledger does not exercise denial fallback; separate policy_resource_fallback result, exact tested revision and exit code not supplied. Synthetic single-run P50 only, no P95 or repeated-run uncertainty; partial closures have isolated background, not representative of all real graphs. Do not tune on this holdout. Performance objective demonstrated on supplied run; final resource-contract acceptance pending separate test. No production changes or F.6.5.

#### F.6.4-R1 — resource contract validation
User supplied Windows release test output: policy_resource_fallback passed (1 passed, 0 failed, 143 filtered, 0.00 s; release build 0.49 s). Together with BENCH-054 this satisfies the pending experimental resource-contract gate. F.6.4-R1 experimentally validated; residual performance limitations remain as recorded above. Exact tested git revision and process exit code not separately supplied. No production acceptance, executable changes, or F.6.5 work.

### OPT-07.F.6.5 / F.6.6 — experimental closure
BENCH-055 implementation 9a202d0, registration 46e33d4. User reports exit 0, 1 passed, 0 failed, 2.35 s, peak 1,089,330 attempt ops/sec at 16 workers, and a constrained comparison of 480/480 denied accounted_dense versus 69 adaptive successes. Raw opt07_f65_bench055.txt was not accessible in this turn; these are user-reported figures, not independently verified rows. Full P50/P95, publication counts and denominator reconciliation pending raw log. Attempt throughput includes failures and is not successful throughput. Benchmark uses 240 attempts per worker, two prebuilt immutable snapshots alternated by ArcSwap, three budget regimes, adaptive vs accounted dense; workspace ledger excludes fixture storage. Scientific decision: retain adaptive paths and resource-aware policy as experimental candidates, close OPT-07.F by user authorization, not a production performance guarantee. No universal optimality, freshness certification or production routing approval inferred.
### OPT-07.G — initial controlled core promotion
Commits f6579b16 and 8a7ae31: private core modules for CSR storage, dense workspace, resource ledger, workspace accounting, bounded probe and adaptive impact order. Existing callers unchanged; benchmarks remain test-only. ExecutionTelemetry opt-in facade accepts immutable CSR, snapshot-local root, explicit visit limit, shared ledger and explicit Affected policy; returns original lease-owning results. Per-instance saturating AtomicU64 relaxed counters count successful leaf (including singleton Affected), stack (including non-singleton inline Affected), dense resume, sparse fallback, and terminal workspace-budget failures. Reservation-level denial count remains separate in ledger. Snapshot is observational, not transactional; no automatic Deputy policy mutation, no external exposure or production dispatch. Regression covers routes, terminal denial, invalid root, release and concurrent increments. Non-test build and regression execution pending. Existing generation binding and DAG certification remain prerequisites to live routing.

#### OPT-07.G — non-test release check validation
User-supplied Windows log for commit `536290bb7e196fe73782b68d7a7c340db12ac5ab`: `cargo check --locked --release --target x86_64-pc-windows-gnu --bin madar-model-core` completed successfully in 3.36 s, with zero compilation errors and zero deprecation warnings. The `validated_rows` test-only gate and `fetch_update` deprecation were corrected. 67 dead-code warnings remain; this is a non-test release check, not a linked executable build or live routing validation. Prior regression on `6b6b03a`: 127 passed, 0 failed, 19 ignored (1.45 s); post-fix regression not yet reported. No live core/Deputy integration or production acceptance authorized by this record. Documentation-only update.


#### OPT-07.G.2–G.5 — controlled snapshot integration
User-reported release checks and regressions: b4f77df 2.67 s / 128 passed (0.66 s); 1e21a6c 3.01 s / 129 passed (0.94 s); 2ba7522 3.30 s / 130 passed (0.73 s, exit 0). G.5 introduces an internal explicitly authorized experiment holder, immutable CSR publication via ArcSwapOption CAS, generation embedded in the snapshot, shared 64 MiB experimental logical ledger with retained payload leases and validation scratch admission. Source graph construction, allocator overhead and root vectors are outside ledger accounting; this is not a process RAM cap. Generation-bound dense roots, no automatic publication of policy candidates, no user routing, no automatic learning. Authorization/provenance remain trusted caller obligations, no external endpoint. G.5 compilation and regression pending; no claim of warning elimination or performance improvement.


#### OPT-07.G closure / OPT-08.1 initial extraction
User-reported release checks and regressions: 3a196a7 2.33 s / 131 passed (0.64 s); b31ec6b 2.23 s / 132 passed (0.56 s); 579c506 1.50 s / 132 passed (0.56 s, exit 0), warnings 78 to 27. OPT-07.G implementation closed with residual warnings and no production routing or automatic learning. OPT-08.1 adds bounded single-statement MySQL hierarchy extraction for one indexed book referenced by a current approved Fast A&Q entry, plus explicit trusted operator approval. This is eligibility, not blanket scholarly approval or semantic inference. Chunk payload uses SHA2 text digest inside typed BLAKE2b identity; no raw text in graph. Snapshot reflects statement-time state, not continuous revocation. No schema migration. Fixture contract pending local validation; real MySQL integration not yet tested.


#### OPT-08.2 live MySQL acceptance / multi-book internal extraction
User-reported live MySQL contract on 0508511 passed (0.08 s): publication 146 us, experiment 29 us, total cycle 7533 us; cleanup verified across all five fixture tables. Multi-book internal API accepts explicit (book ID, approval ID) pairs, at most 1024 distinct books, cumulative node/edge bounds, per-book validation and disjoint forest with one experiment root per book. No cross-book semantic edges or automatic policy application. Each SQL read has its own statement snapshot, not a batch-wide transaction; source memory is not a process RAM cap. Existing HTTP routes unchanged. Multi-book fixture regression and live database validation pending.


#### OPT-08.4 live multi-book acceptance / OPT-09.1 Django bridge
User-reported live MySQL contract on 8780e09 passed (0.10 s, exit 0), publication 77 us, experiment 18 us; cleanup verified in all five fixture tables for both books. OPT-09.1 adds a staff/active-superuser-only Django JSON bridge at /api/deputy/admin/ (GET settings; POST explicitly approved single or multi-book cycle). CSRF protection, fixed loopback upstream, no redirects or environment proxies, server-only MADAR_DEPUTY_ADMIN_TOKEN, bounded request and response. Existing Deputy page also requires staff access. Operator attestations remain explicit, not independent scholarly verification. Rust unchanged; Django tests and live bridge validation pending.


#### OPT-09.2 native typed synthesis (conservative extractive contract)
Internal Rust-only typed graph builder with BLAKE2b-512 identities, separate DerivedFrom dependency DAG and Supports/RelatedTo semantic edges. MySQL single-statement extraction requires a current approved single-book Fast A&Q reference, indexed book and stored finite float32 vectors. Supports requires exact byte equality of approved answer and chunk plus matching SHA-256 digest; RelatedTo denotes identical vector bytes with identical model/version, not entailment. Claim is a digest reference to the approved answer, not generated prose. Limits: MAX_NODES/MAX_EDGES plus 1024 sources, 4096 dimensions, 16 KiB per vector; not a process-wide RAM cap. No HTTP wiring, policy publication, training or automatic learning. No novel scientific inference or independent scholarly verification claimed. Unit and live MySQL validation pending.


#### OPT-09.3 cosine semantic discovery
User-reported OPT-09.2 acceptance on 8012994: non-test build 1.95 s; 137 regression tests passed in 0.58 s, exit 0. OPT-09.3 replaces identical-vector chaining with bounded directed cosine top-8 neighbors per Evidence source (incoming degree not capped). Float32 stored values widen to f64; squared norms computed once; positive dot and squared threshold admission without division. Threshold integer millionths (default 900000); rank integer billionths of squared cosine via bounded binary search, descending score then ascending full BLAKE2b-512 target identity. Fixed accumulation order; no claim of bit-identical behavior across all compiler/CPU configurations. Same model/version/dimension required. At most 1024 sources, O(N²D) pair work, O(ND+NK) vector/candidate storage; cumulative edge budget checked before semantic insertion. Reciprocal semantic edges allowed, never part of computational DAG. Supports and governance unchanged; no automatic learning. New tests pending local execution.


#### OPT-09.4 multi-book typed synthesis
User-reported OPT-09.3 acceptance on c4d52ca: non-test build 1.60 s, 140 regression tests passed in 0.58 s, exit 0. Multi-book typed synthesis combines separately approved single-book inputs; exact matching approved answer digests share a claim with all supporting evidence, never cosine-based entailment. Global 1024 source cap and directed top-8 cosine across books. Contradicts is semantic only, canonical symmetric pair, explicit trusted reviewer attestation required, not independently authenticated by kernel. Allocation-free summary and per-claim distinct supporting book iterator (graph scans, not constant-time). Existing single-book claim identity retained for canonical lowercase digests; multi-book identity binds sorted approval references. SQL reads remain separate snapshots; adapter may temporarily read one additional bounded book before rejecting aggregate overflow. No HTTP, schema, learning or policy changes. Tests pending.


#### OPT-09.5 linear claim analysis
User-reported OPT-09.4 acceptance on 6601461: non-test build 1.86 s, 143 regression tests passed in 0.61 s, exit 0. ClaimReport uses direct parent and owner arrays, grouped support edges and book-index stamps; O(V+E) time and O(V+E) scratch on validated synthesized graphs. Validation now enforces unique Chunk/ Evidence provenance parent and at most one supported Claim per Evidence (existing exact-answer synthesis contract). Contradictions count once per incident claim per edge, including both endpoints supporting the same claim; Unsupported takes precedence over Contested, then Uncontested. Status describes recorded evidence only, not scientific truth. Compatibility iterator delegates to analysis; aggregate summary remains allocation-free. No learning, policy, database or HTTP changes. Local validation pending.


#### OPT-09.6 typed synthesis integration
User-reported OPT-09.5 acceptance on 27995ef: non-test build 2.02 s, 145 regression tests passed in 0.59 s, exit 0. Rust POST /api/deputy/admin (also trailing slash) action synthesize_typed uses existing loopback bearer authorization, explicit approved=true and four governance attestations. Django staff/CSRF bridge forwards only validated fields. Read-only synthesis returns deterministic summary and claim JSON capped at 256 KiB (oversized reports rejected, not truncated); no publication, learning, training or policy mutation. No external contradiction attestations accepted by this action. Live ignored MySQL test uses two temporary books, exact approved answers and nonidentical f32 vectors, existing RAII cleanup and vector cascade verification. Cleanup is best effort on unwind, not guaranteed on process abort or database failure. Local compilation, live test and HTTP validation pending.


#### OPT-09.7 administrative panel and OPT-09 closure
User-reported OPT-09.6 acceptance on eeebc17: non-test build 2.23 s (28 warnings), 145 regression tests passed in 0.59 s, live MySQL opt09_6_live_mysql_typed_synthesis passed in 0.11 s, exit 0. The live test contract verifies two books, two chunks, two evidence nodes, one shared claim, six DerivedFrom, two Supports, two directed RelatedTo, zero Contradicts, two supporting books/evidence, uncontested status and cleanup including vectors. These counts are test assertions, not a separately supplied raw log. OPT-09.7 adds staff-only explicit synthesis form, manual approved ID pairs (Rust verifies approvals), bounded report schema validation and isolated mocked Django tests. No Rust or database changes; automatic learning remains false. Package status: **Closed / Validated**.

Final OPT-09.7 acceptance (user-reported, commit `f1ec9c0`): Django 5.2.20; command `.\venv\Scripts\python.exe manage.py test main.test_deputy_admin --verbosity 2`; all 5 tests passed in 0.082 s, status OK, exit code 0. This closes OPT-09.1–OPT-09.7 under the recorded acceptance scope. The Django tests mock the Rust HTTP response; browser rendering and end-to-end live HTTP are not independently verified by this run. Documentation-only closure; no Rust, Python or database changes.


#### OPT-10.1 bounded multi-step epistemic propagation
OPT-09 remains Closed / Validated. TypedGraph accepts explicit Claim -> Claim DerivedFrom dependencies; computational DAG validation and reverse Kahn traversal enforce maximum 16 claim dependency edges (base depth zero). Semantic edges never enter the dependency DAG. ReasoningStep and ReasoningChain report local support, premise IDs, propagated status, longest depth, minimum distinct supporting Book identities per reachable step and exact distinct reachable supporting Evidence identities. Fixed 1024 claim / 1024 evidence analysis caps and 16-word bitsets provide bounded O(V+E) time and scratch, including diamond deduplication; oversized analysis rejects rather than approximates. Contested takes precedence over Unsupported in this new analysis, with contested_ancestors counting strictly ancestral locally contested claims (self is reflected in status, not ancestor count). Missing support propagates; Supports requires matching DerivedFrom for analysis. Distinct book IDs do not establish independent scholarly sources. Explicit supplied graph relations are not proof of entailment; no inference generation, automatic learning, weight training, HTTP integration or policy publication added. Existing claim report semantics unchanged. Five unit tests cover three levels, diamond conflict propagation, cycle rejection, depth boundary, missing support and semantic isolation. Local build and regression pending.

#### OPT-10.2 approved derivation receipts and bounded structured reporting
OPT-10.1 validated by operator on eaa5eea: non-test build 5.04s, 38 warnings, all 150 regression tests passed, exit 0.

Scientific and technical basis:
- W3C PROV-DM (2013), https://www.w3.org/TR/prov-dm/#component2 : claim entities and explicit derivation activity identifiers motivate provenance receipts. This is a local mapping, not full PROV conformance.
- Prakken (2010), An abstract framework for argumentation with structured arguments, https://doi.org/10.1080/19462160903564592 : explicit premises and inference structure motivate the dependency DAG; no strict/defeasible rule calculus, preference semantics or ASPIC+ acceptability engine is claimed.
- Rust std HashMap https://doc.rust-lang.org/std/collections/struct.HashMap.html and slice sorting https://doc.rust-lang.org/std/primitive.slice.html#method.sort_unstable_by : expected constant-time identity lookup and canonical in-place unstable sorting of fixed-width identities. Existing EvidenceIdentity BLAKE2b-512 is reused, not std hashing for receipts.

One approved conjunctive premise set per dependent, unique nonempty derivation ID (max 256 bytes), existing Claim endpoints only, no duplicate premises. Local owned graph and receipts returned together only after validation and bounded reasoning analysis; no database transaction or persistent publication. Receipt digest binds domain typed-derivation-v1, dependent identity and sorted concatenated 128-character premise hex identities; external derivation ID excluded intentionally. Digest is not a signature or proof of entailment, nor a transitive graph commitment. Receipts retain external ID separately. Existing exact approved claims are the only endpoints; no new claim text or rule execution. 

Engineering: reuse indexed adjacency and 1024-bit sets from OPT-10.1 instead of duplicating inference trees or enumerating paths. For D premise edges, canonical sorting costs O(sum k log k), expected lookup O(V+D), temporary canonicalization O(max k), receipts O(number of derivations), graph O(V+E+D). Fixed 16-word bitsets retain bounded linear propagation, excluding sorting and existing cosine synthesis. No benchmark superiority claimed. JSON includes complete reasoning_chains, rejects reports over 256 KiB, retains automatic_learning false; no weight training or policy changes. Existing claims remain local reports; reasoning_chains are propagated reports. Internal derivation API not wired to HTTP/DB; receipts returned to internal caller, not persisted or serialized in JSON. Four new tests; build and regression pending.

#### OPT-11.1 governed teacher trace distillation
OPT-10.2 validated by operator on 485ffbc: non-test build 2.13s, 32 warnings, 154 regression tests in 0.55s, exit 0.

Scientific basis: Shinn et al. Reflexion (2023), https://arxiv.org/abs/2303.11366 — episodic feedback without weight updates; Wang et al. Voyager (2023), https://arxiv.org/abs/2305.16291 — reusable verified skill assets; W3C PROV-DM component 3 https://www.w3.org/TR/prov-dm/#component3 — agent attribution; Dung (1995) https://doi.org/10.1016/0004-3702(94)00041-X — argument acceptability motivates conservative conflict gating. These motivate design, not claims of full Dung semantics, PROV compliance, actual episodic memory, skill execution or prevention of catastrophic forgetting.

Local proposed ranking heuristic (not calibrated probability): contested (including own conflict or contested ancestors) -> QuarantinedContested, zero; otherwise unsupported or zero support -> RejectedUnsupported, zero; otherwise Distilled with floor(1000000 * B * R * 16 / ((B+1)*(R+2)*(16+depth))). B=min supporting distinct book IDs, R=distinct reachable evidence, both capped at 1024, depth capped at 16. Integer u64 numerator <= 16,777,216,000,000; monotonic support saturation and depth discount. No evidence count can override a hard gate. Constants are engineering choices pending calibration, not sourced optimal weights. Distinct books are not necessarily independent. Teacher identity never increases score.

Trace metadata bounded, operator approval mandatory, one derivation per dependent inherited from OPT-10.2, all-or-nothing structural validation. Summary digest is a supplied 64-hex reference, not independently verified text. BLAKE2b-512 experience identity binds direct derivation receipt and length-prefixed trace ID/model/version/normalized summary digest, independent of premise order; no signature or transitive commitment. Metadata retained in returned records; JSON reports IDs and numeric metrics, not raw metadata. Shared DAG and indexed report lookup avoid path duplication; expected O(V+E+D) analysis under existing fixed bounds, canonical premise sorting and final O(T log T) ranking additional; O(V+E+D+T) scratch under bounds, existing cosine cost excluded. No new dependencies. Unsupported gate tested directly: existing approved-book synthesizer rejects missing exact support before producing a graph, so unsupported verdict is defensive and not normally reachable through valid current inputs. No HTTP, persistence, model calls, automatic learning, weight training or automatic skill admission. Five tests added; build/regression pending.

#### OPT-11.2 governed skill synthesis and conservative teacher calibration
OPT-11.1 validated by operator on 53109f7: non-test build 2.04s, 40 warnings, 159 tests in 0.56s, exit 0.
References: Laird, Rosenbloom & Newell (1986), Chunking in Soar, https://doi.org/10.1007/BF00116249 ; Wang et al. Voyager https://arxiv.org/abs/2305.16291 ; Wilson (1927) https://doi.org/10.1080/01621459.1927.10502953 ; Brier (1950) https://doi.org/10.1175/1520-0493(1950)078%3C0001:VOFEIT%3E2.0.CO;2 . Chunking and reusable skills motivate descriptors, not executable production rules. Wilson motivates small-sample caution; Brier motivates future held-out probability evaluation. Neither is the implemented formula. Weighted Beta(1,3) pseudo-count posterior mean floor(1e6*(S+1)/(S+3C+U+4)); one success 400000, one success plus conflict 250000. This is a generalized weighted heuristic, not Wilson interval, Brier score or calibrated probability. Skill confidence is minimum of floor(evidence_ppm*teacher_ppm/1e6) across supporting experiences; never boosts evidence. Minimum books and maximum depth, sorted union of premises (conjunctive conservative descriptor, not alternative rule semantics), sorted experience IDs. Same target with any quarantined/unsupported record in batch is blocked. Target claim added to distilled record; mapping keyed by experience ID, direct receipt recomputed to reject mismatched premises. Trust boundary: internal validated records only; no fresh graph validation, persistent history, independent samples, model authentication or execution. Skill ID binds target, canonical premise and experience sets, not changing scores. Bounded 1024 records and premises per record, expected indexed grouping O(T+P), sorting O(P log P + T log T), scratch O(T+P), P total input premises; integer arithmetic bounded. JSON cap 256 KiB, rejects oversize; existing typed report includes empty skill_library preview to wire non-test reporter without automatic distillation. No actual teacher inputs on HTTP, no persistence, automatic_learning false, skill_execution false, no weight updates. Five tests added; validation pending.

#### OPT-11.3 governed composition and cross-book candidate discovery
OPT-11.2 validated by operator on 72928b5: non-test build 2.16s, 39 warnings, 164 tests in 0.75s, exit 0.
References: Forgy (1982), Rete https://doi.org/10.1016/0004-3702(82)90020-0 ; Swanson (1986), Undiscovered Public Knowledge https://doi.org/10.1086/601720 ; Eiter, Ianni & Krennwallner (2009), Answer Set Programming: A Primer https://doi.org/10.1007/978-3-642-03754-2_2 . These motivate forward matching, literature bridges and conservative dependency semantics; no full Rete network, ASP solver or three-concept ABC inference is implemented.
Composition uses synchronous rounds, unique target per skill, initial unblocked claims, only earlier-round premises, at most eight rounds and eight distinct rule firings per descriptor. Unseeded cycles cannot fire; externally supplied seeds are trusted facts and are not rederived. Canonical topological skill order and sorted initial premises bind BLAKE2b-512 capability ID. Descriptor corresponds conceptually to Capability kind 7; no registry node publication. P starts 1e6, each distinct skill multiplies P by skill ppm / 1e6 with floor; final floor(8P/(7+depth)). No score exceeds weakest skill. Bounded repeated scans O(8*(T+P)) excluding sorting and bounded proof merging; no exponential path enumeration.
TypedGraph retains original book labels and directed top-K squared cosine ranks in side maps (previously discarded). Discovery only considers supported evidence from different books and different uncontested claims, excludes explicit conflicts, canonical symmetric deduplication. Score floor(rank_billionths*min(supporting_books_a,supporting_books_b)/(1000*(1+min(...)))) with book count capped 1024. Integer ranking, existing vector cosine computation still floating point. Candidate pair is a semantic bridge, not a novel proven claim or complete ABC hypothesis. Distinct books not necessarily independent. Discovery O(V+E+R log R) under fixed reasoning bounds, R candidate pairs, memory O(V+E). No new dependencies. JSON 256 KiB cap, hypotheses pending approval, live typed report exposes discovery and empty capability preview; no actual skill execution, automatic learning, weight training or persistence. Four tests added; build pending. Sources bibliographic links not independently full-text reviewed.

#### OPT-12.1 governed MySQL persistence
OPT-11.3 validated by operator on b36026e: non-test build 2.85s, 39 warnings, 168 tests in 0.61s, exit 0.
Reference: MySQL InnoDB transaction model https://dev.mysql.com/doc/refman/8.4/en/innodb-transaction-model.html ; locking reads https://dev.mysql.com/doc/refman/8.4/en/innodb-locking-reads.html ; CREATE TABLE https://dev.mysql.com/doc/refman/8.4/en/create-table.html . Official reference links; not independently reviewed in this run.
Four additive InnoDB tables: deputy_teacher_calibrations (full binary-collated model/version key 191/128 characters, reject longer rather than silently alias prefixes), deputy_distilled_experiences (128 ASCII binary hex PK, claim/verdict and teacher indexes), deputy_distilled_skills (canonical JSON lists, inactive default, claim and active/rank indexes), deputy_cross_book_discoveries (pending review default, book pair and review/rank indexes). No destructive DDL added. Existing init_schema behavior unchanged.
Internal CycleApproval-gated append-only transaction validates bounds and descriptor consistency, locks calibration rows in sorted teacher order, checked-adds counts and recomputes floor(1e6*(s+1)/(s+3c+u+4)) using u128 to prevent lifetime overflow. Strict duplicate primary key failure rolls back all writes and counters; caller must not treat duplicate as success. Concurrent deadlocks may require retry of entire transaction. Skills must reference same-batch distilled experiences, cannot target a same-batch blocked claim; identity and canonical list checks, no re-verification of underlying KB or teacher trace. Existing historical skills are not automatically rescored or revoked; persisted confidence is batch-time score, not live authorization. No automatic learning, weight training, skill execution, activation or HTTP/Django changes. Reads sorted and fail closed above 4096 rows, bounded individual JSON lists, not a total process memory limit. Only calibration and skill load APIs added; experiences/discoveries persisted and verified via SQL in live test. One unit test and one ignored live test, unique fixture IDs, best-effort RAII cleanup on unwind plus explicit cleanup verification; process crash not covered. Build and live validation pending.

#### OPT-12.2 — RULE-UEGDI-017 skill lifecycle and source invalidation
Operator validated OPT-12.1 at 4a4215a: non-test build 2.97s; 169 regression tests 0.68s; live MySQL 0.38s, exit 0, all four fixture tables cleaned.
Additive information_schema-guarded migration backfills BLAKE2b-512 structural signature over target and sorted fixed-width premise identities; unique index enforces one structure. Legacy rows lack source provenance and are disabled/needs_review. Existing duplicate structures cause migration to fail closed for manual review (no destructive dedup migration). Run schema initialization with a single migrator; DDL is not transactional.
Stable stored skill_id is the first admitted descriptor ID, not recomputed after support union. New inputs still verify original descriptor hash; stored merged rows validate shape, not original content hash. Atomic merge unions canonical support IDs and book IDs, takes minimum confidence/books and maximum depth, disables skill pending review; invalidation is sticky. Duplicate experiences still roll back counters and all writes. Source mapping is explicitly supplied by authorized caller per experience, not inferred from opaque hashes; legacy API remains usable but creates needs_review skills with unknown provenance. Mapping is trusted, not independently verified against KB; no automatic book-change hook in this step. Explicit invalidation uses JSON_CONTAINS scan; no reverse index. Unknown provenance requires separate review/reconstruction; no automatic reactivation of invalidated skills. Lifecycle transitions are restricted; active feedback increments checked counters and disables on failures >=3 and failures > successes. Feedback is operator-attested, not independently observed execution; no execution path enabled.
Persisted report is appended to existing typed synthesis response, no route changes; separate reads are not a consistent transaction snapshot. Existing 256 KiB combined report limit retained; oversized reports fail closed. No Django, HTTP route, automatic learning, training or skill execution changes. Unit and ignored live test added; validation pending.

#### OPT-12.3 — reverse book index and governed administrative actions
OPT-12.2 validated by operator at 7bc4f41: non-test build 2.32s, 43 warnings, 170 regression tests in 1.01s, both live MySQL tests in 0.28s, exit 0 and complete cleanup.
Additive InnoDB deputy_skill_source_books table, composite primary key (book_id,skill_id), reverse skill index and cascading skill FK. Startup backfill reads canonical JSON under transaction locks; repeat insert is idempotent. Single migrator required. Merge inserts all source links in the same transaction. RULE-UEGDI-017 uses indexed locking reads and updates matching skills, with book-row lock and same transaction in delete_book, clear_book_chunks, set_content_hash and disabling set_book_active. Hash setter conservatively invalidates even on identical values. No automatic reactivation. No book FK because historical provenance survives book deletion and existing source mappings can refer to absent books. Source mappings remain caller-attested; concurrent publication of stale evidence after a book mutation is not prevented by this index alone; source version validation is future work. Other book mutation paths are not covered. Deadlocks may abort transactions; caller must retry safely. Backfill is not paginated.
Existing Rust POST /api/deputy/admin accepts skill_lifecycle (active or needs_review) and skill_feedback (strict boolean), under existing loopback Bearer and four approval flags. No new route or Django change. Returns persisted library with learning and execution disabled. Mutation commits before report reads: report failure does not roll back mutation, so feedback must not be blindly retried. Feedback remains operator-attested and has no idempotency key. No automatic execution or training. Unit parser and isolated live hook tests added, pending local validation.

#### OPT-13.1 — transactional audit and selective chunk reconciliation
OPT-12 closed at ae85ff5: operator reports release check 2.46s, 171 regression tests 0.89s, three live MySQL tests 0.93s, exit 0 and full cleanup.
Additive InnoDB audit table records creation, merge, lifecycle, feedback and invalidation in the same transaction. Creation has null previous state/confidence. No cascading audit FK or production delete API; privileged SQL can still modify history. No fabricated legacy events. Test-only cleanup explicitly deletes fixture events; older test cleanup may leave audit history.
Chunk table records exact text SHA-256, book and chunk IDs, cascading skill FK. Idempotent migration defaults completeness to false. Governed registration validates current hashes and all supporting book IDs under locks, requires pending review and caller attestation of complete dependency coverage. Merge clears coverage conservatively. Reconciliation invalidates missing/changed chunks and incomplete provenance, preserving unchanged complete dependencies. Existing whole-book hooks remain conservative, including set_content_hash. Selective reconciliation is explicit, not yet integrated into a transactional partial reindex pipeline; no source-version fencing. No automatic learning, execution or training. Latest 64 audit events newest first, truncation flag and 256 KiB cap; separate report reads not a shared snapshot. No Django or HTTP changes. Unit and isolated live test pending local validation.

#### OPT-14.1 — synchronous modular hybrid retrieval
OPT-13.1 validated at 4c32db2: non-test build 2.52s, 172 regression tests 0.54s, live audit/selective invalidation test 1.08s, full cleanup and exit 0.
SemanticCandidateRetriever and CandidateReranker are synchronous replaceable traits. RetrievalQuery bounds text to 8192 bytes, optional finite f32 vector to 4096 dimensions, allowed books to 1024, top_k to 1..50 and upstream ranked chunk IDs to 50. Empty allowlist denies all. MySQL adapter uses parameterized natural-language FULLTEXT and exact binary allowlist, active/indexed books only; independently validates upstream vector IDs against the same database scope. Raw query vector is reserved for future vector backends, not scored by MySQL. No Qdrant connection or new dependency. Candidate pool at most 100, output at most 50. Fixed two-channel RRF maximum 2/61, missing ranks zero, exact rational integer floor: both ranks a,b yield floor(61000000*(120+a+b)/(2*(60+a)*(60+b))); single rank a yields floor(61000000/(2*(60+a))). Tie order book then chunk ID; duplicate candidates merged by best rank. MySQL lexical rank depends on corpus, tokenizer, stopwords and server configuration; integer fusion deterministic for fixed ranks, not a calibrated probability. FULLTEXT migration checks named index and definition, may require substantial disk/time and single migrator. MySQL FULLTEXT visibility and concurrent corpus changes are not guaranteed by integer fusion; candidate results are not approved evidence and require downstream KB validation. No existing search route switched, no Django or HTTP changes. Unit and isolated live tests added; local validation pending.
