# Madar-LLM v2 — training contract

Governing rule: `docs/rules/RULE-MADAR-LLM-V2-001.md`. This directory holds
templates and runner scripts only — **no trained model lives here until a
real job produces safetensors/GGUF artifacts** (both are git-ignored).

## Tracks

| Track | Method | Config | Schedule (D4) |
|---|---|---|---|
| `weekly_books` | Full fine-tuning, LR 1.0e-5, `{"text": ...}` JSONL | `configs/weekly_books.yaml` | weekly / new-volume triggered |
| `nightly_experience` | LoRA r16/a32/all-linear, LR 1.0e-4, Q → reasoning path → verified A | `configs/nightly_experience.yaml` | daily 02:00 idle window only |

Base model is always an existing Qwen (`Qwen/Qwen3.5-9B` default) with its
original tokenizer. Never train a model/tokenizer from scratch.

## Dataset contract

The Rust core exporter writes one fresh directory per export:

```
<job_dir>/train.jsonl          # 95% (group-wise split: book / question)
<job_dir>/eval.jsonl           # 5%
<job_dir>/dataset_info.json    # LLaMA-Factory entries madar_<track>_train/eval
<job_dir>/export_stats.json    # provenance: target mix, export salt, actual mix, skipped accounting
```

Weekly rows are `{"text": ...}` (≥50 chars, corrupt/U+FFFD text dropped,
exact-duplicate SHA-256 removed). Nightly rows are chat `messages`; a row
contains the `Reasoning:` segment **only** when the approved source record
has a `reasoning_path` — plain Q/A rows are never labelled as reasoning.
Language buckets are `fa-AF` / `en` / `ar` / `unknown`; the registry locks
`sample_count` and the actual language mix to these export stats. The
per-track **target** mix steers group selection: whole book/question groups
are selected (deterministic per-export rotation) until each language reaches
its target share, and groups beyond the target rotate into later exports
instead of being excluded forever — every exclusion is counted in
`export_stats.json`. Targets default to equal thirds (D1) and are adjustable
per track in Model Panel → Model Evolution (persisted in MySQL, validated by
the Rust core). A language set to 0 ppm, and the `unknown` bucket, are
excluded from that export and accounted as skipped.

## Running a job

1. The runner enforces the idle gate itself: it queries the Rust core's
   token-gated status route (`MADAR_CORE_URL`, default
   `http://127.0.0.1:8095`) and refuses to start unless the gate reports
   `allowed` for the track (enabled, 0 active chats, idle ≥ minimum, enough
   new samples, GPU < 1000 MB used). Set the same
   `MADAR_EVOLUTION_ADMIN_TOKEN` (≥32 chars) in the Django, Rust-core and
   training-host process environments; without it the runner fails closed.
   The Model Panel → Model Evolution page shows the same gate for operators.
   No scheduler (cron/Task Scheduler) is installed by this repo; the
   operator/scheduler invokes the runner explicitly.
2. Export the new samples: Model Panel → Model Evolution → "Export new
   weekly/nightly samples" (or `POST /api/model-evolution/export/` with
   `{"track": ...}`). The Rust core re-evaluates the idle gate live and
   refuses with 409 unless it allows the track right now; the weekly track
   also enforces `weekly_interval_secs` since its last successful export
   (`evolution.weekly_books.last_export_unix`). A successful export lands in
   `model_evolution/exports/<track>/<yyyymmdd>-<salt>/` (repo-relative;
   salt = the persisted per-export rotation counter) and moves the
   new-sample baseline forward. That directory is the `<job_dir>` below.
3. Run the job (PowerShell or bash; same contract):

```bash
python3 model_evolution/scripts/run_training.py nightly_experience \
  <job_dir> madar-v001-20261225 --authorized-idle-job \
  --config model_evolution/configs/nightly_experience.yaml \
  --converter /path/to/llama.cpp/convert_hf_to_gguf.py \
  --eval-file /path/to/fixed_eval.jsonl \
  --eval-endpoint http://127.0.0.1:8093/v1/chat/completions
```

`run_training.py` generates an effective config (`dataset_dir` = job dir,
`output_dir` = `model_evolution/safetensors/<tag>`), trains with
LLaMA-Factory, merges the nightly LoRA adapter, converts to
`model_evolution/gguf/<tag>.gguf`, evaluates the candidate, and writes
`model_evolution/artifacts/<tag>.json` with SHA-256 hashes of all artifacts.
It refuses to overwrite any existing artifact and fails closed without
GPU telemetry.

The legacy wrappers `train_idle.ps1` / `train_idle.sh` remain for operators
with their own train/convert/evaluate adapter executables; they enforce
the same explicit-authorization and GPU-snapshot gate.

## Fixed evaluation set

`scripts/evaluate.py` requires the owner's fixed file: exactly 50 `eval`
questions + 20 `reasoning` questions across fa-AF/en/ar, each with a
reference answer and optional `required_terms`. The eval content itself is
owner-supplied data and is intentionally not invented here. The report it
writes (evaluator id + eval-file SHA-256 + global/per-language ppm scores)
is the provenance stored in `model_registry` at evaluation time.

## Registration and promotion

Registration (`training`), evaluation recording (`evaluating`) and the
per-track promotion gate (`active` per track; rollback when either score
regresses, D2) are Rust-core/MySQL operations. Artifact files must exist
with matching size/SHA-256 at registration and are re-verified at promotion.
Nothing in this directory switches the running chat model automatically.
