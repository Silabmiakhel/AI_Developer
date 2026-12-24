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
