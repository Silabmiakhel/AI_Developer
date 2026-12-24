# RULE-MADAR-ENGINEERING-002 — Foundational engineering policy
Status: approved user requirements; architecture candidates below are proposals, not implemented capabilities.

## User requirements (original)
چون در ابتدا راه هستیم ازت میخواهم هر چه میکنی مستند باشد فوکس بالای سرعت بیشتر مدل بکنی معماری به شدت عمیق طراحی بکنی از عمیق ترین و پیشرفته ترین تکنالوژی های مدل الگوریتم ها فنکشن ها ساختار و غیره استفاده بکنی.

مواردی که باعث افزایش هوش سیستم میشود را همیشه پیشنهاد بده. پیشنهادت سطحی نباشد که فقط باعث اضافه شدن چند قطعه کود یا یک ویژگی شوند بلکه خیلی عمیق سیستم را متاثر بکند از سرعت و دقتش.

ساختار پروژه برایم خیلی مهم است فایل ها را انباشت نکن ساختار منظم پوشه ها فایل ها کودها رهنمایی ها الگوریتم ها فنکشن ها و همه باید منظم باشد بیشتر از سیاست جدا سازی و مستقل سازی استفاده بکن
برای سیستم یک هسته عمیق طراحی بکن که همه اجزا به ان متصل باشند.

## Mandatory engineering gates
- Prioritize end-to-end speed with low resources, then answer quality, subject to mandatory grounding and correctness constraints. Measure rather than assume improvements.
- Preserve existing approved architectures and repository integrity. Map every new proposal to existing architecture IDs before implementation.
- Rust owns custom computation; Django owns UI/auth/admin. Central core coordinates through typed interfaces, not a monolithic file or global lock. Separate domain, orchestration, ports, adapters and infrastructure; avoid dependency cycles.
- Each architecture, algorithm, function contract, technology and rule has a stable ID, purpose, inputs/outputs, invariants, complexity, failure behavior, dependencies, source references, tests and benchmark evidence. Technology registry and corresponding module Settings visibility are mandatory.
- Compare against simpler baselines on identical hardware and reviewed multilingual datasets. Record TTFT, P95, throughput, peak RSS, CPU/GPU usage, retrieval recall, evidence correctness, abstention and false acceptance. No unmeasured speed claims.
- Prefer incremental reversible migration with compatibility tests; no arbitrary deletion or speculative dependency adoption.

## Candidate foundational work (requires mapping to approved architecture)
1. Typed execution planner and resource-aware scheduler: bounded queues, cancellation, deadlines, backpressure, budgeted model escalation.
2. Shared evidence representation and versioned provenance graph: retrieval, reasoning, verification and learned skills share traceable evidence, never bypass KB-only policy.
3. Resident model/index lifecycle and memory budget: immutable snapshots, bounded caches, batching, model-specific KV reuse with strict invalidation.
4. Adaptive computation and validated skill transfer: calibrated routing, uncertainty, counterexamples, held-out evaluation and approved promotion; no uncontrolled weight changes.
5. Modular runtime interfaces and capability registry: explicit dependencies, stable contracts, replaceable model adapters, observability.

## Reference starting points (not benchmark evidence)
https://doc.rust-lang.org/book/ch16-00-concurrency.html
https://tokio.rs/tokio/topics
https://github.com/ggml-org/llama.cpp
https://github.com/facebookresearch/faiss/wiki/Threads-and-asynchronous-calls
https://arxiv.org/abs/2309.06180 (PagedAttention)
https://arxiv.org/abs/2211.17192 (speculative decoding)
