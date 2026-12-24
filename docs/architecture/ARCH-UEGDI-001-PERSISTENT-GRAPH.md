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
