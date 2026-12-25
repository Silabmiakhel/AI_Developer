#!/usr/bin/env python3
"""Run one governed Madar-LLM v2 training job end to end.

Pipeline: LLaMA-Factory train -> (nightly only) LoRA merge/export ->
llama.cpp GGUF conversion -> fixed-set evaluation -> artifact manifest
with SHA-256 hashes for every produced file. The manifest is the input
for registering the version in `model_registry` (Rust core); this script
never touches the chat model and never promotes a version.

Preconditions (fail-closed):
  * `--authorized-idle-job` is passed explicitly;
  * `nvidia-smi` reports < 1000 MB used on every GPU;
  * the Rust core idle gate reports `allowed` for the track (queried
    directly from `POST /model-evolution/status` with
    `MADAR_EVOLUTION_ADMIN_TOKEN`; chat activity is visible only there);
  * the job directory is a Rust export (train/eval/dataset_info.json)
    whose recorded track matches this invocation;
  * the version tag is `madar-vNNN-YYYYMMDD` and no artifact for it exists.
Every precondition fails closed: any doubt (no token, core unreachable,
gate not allowed, GPU busy, mismatched export) refuses the job. The gate
is evaluated at job start; suspend-on-load during a long job remains
future work (master plan section 60) and is not claimed here.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import urllib.error
import urllib.request
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]          # model_evolution/
REPO = ROOT.parent
TAG_PATTERN = re.compile(r"^madar-v(\d{3})-(\d{8})$")


def sha256_file(path):
    hasher = hashlib.sha256()
    with open(path, "rb") as handle:
        for chunk in iter(lambda: handle.read(1024 * 1024), b""):
            hasher.update(chunk)
    return hasher.hexdigest()


def check_gpu_idle():
    tool = shutil.which("nvidia-smi")
    if not tool:
        raise RuntimeError("nvidia-smi not found; refusing to train without GPU telemetry")
    out = subprocess.run(
        [tool, "--query-gpu=memory.used", "--format=csv,noheader,nounits"],
        capture_output=True, text=True, timeout=60,
    )
    if out.returncode != 0 or not out.stdout.strip():
        raise RuntimeError("nvidia-smi failed; refusing to train without GPU telemetry")
    for line in out.stdout.splitlines():
        used = int(line.strip())
        if used >= 1000:
            raise RuntimeError(f"GPU busy: {used} MB used (>= 1000 MB gate)")


def check_core_gate(track, core_url):
    """Fail closed unless the Rust core idle gate allows this track now."""
    token = os.environ.get("MADAR_EVOLUTION_ADMIN_TOKEN", "")
    if len(token) < 32:
        raise RuntimeError(
            "MADAR_EVOLUTION_ADMIN_TOKEN is not configured (>= 32 chars); "
            "refusing to train without an authoritative idle-gate check")
    body = json.dumps({"action": "status", "token": token}).encode("utf-8")
    req = urllib.request.Request(
        core_url.rstrip("/") + "/model-evolution/status",
        data=body, headers={"Content-Type": "application/json"}, method="POST")
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            data = json.loads(resp.read().decode("utf-8", errors="replace"))
    except (OSError, urllib.error.URLError, ValueError) as exc:
        raise RuntimeError(f"Rust core idle gate unreachable: {exc}") from exc
    if not isinstance(data, dict) or data.get("ok") is not True:
        raise RuntimeError("Rust core idle gate did not return ok status")
    gate = (data.get("gates") or {}).get(track) or {}
    if gate.get("allowed") is not True:
        reasons = gate.get("reasons") or ["gate did not allow"]
        raise RuntimeError(f"Rust core idle gate refuses {track}: {reasons}")


def effective_config(template_path, job_dir, output_dir):
    lines = []
    replaced = set()
    for line in template_path.read_text(encoding="utf-8").splitlines():
        if line.startswith("dataset_dir:"):
            lines.append(f"dataset_dir: {job_dir}")
            replaced.add("dataset_dir")
        elif line.startswith("output_dir:"):
            lines.append(f"output_dir: {output_dir}")
            replaced.add("output_dir")
        else:
            lines.append(line)
    if replaced != {"dataset_dir", "output_dir"}:
        raise RuntimeError("template config must define dataset_dir and output_dir")
    config_path = job_dir / "effective_config.yaml"
    config_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return config_path


def config_value(template_path, key, default=None):
    for line in template_path.read_text(encoding="utf-8").splitlines():
        if line.startswith(f"{key}:"):
            return line.split(":", 1)[1].strip()
    return default


def run_logged(command, log_handle):
    print("running:", " ".join(str(part) for part in command), flush=True)
    result = subprocess.run([str(part) for part in command], stdout=log_handle,
                            stderr=subprocess.STDOUT)
    if result.returncode != 0:
        raise RuntimeError(f"command failed ({result.returncode}): {command[0]}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("track", choices=("weekly_books", "nightly_experience"))
    parser.add_argument("job_dir", help="Rust export directory (train/eval/dataset_info.json)")
    parser.add_argument("version_tag", help="madar-vNNN-YYYYMMDD")
    parser.add_argument("--authorized-idle-job", action="store_true", required=True)
    parser.add_argument("--config", default=None,
                        help="config template (default: configs/<track>.yaml)")
    parser.add_argument("--train-exe", default="llamafactory-cli",
                        help="LLaMA-Factory CLI executable (or MADAR_LLAMAFACTORY_CLI)")
    parser.add_argument("--converter", required=True, help="llama.cpp convert_hf_to_gguf.py path")
    parser.add_argument("--eval-file", required=True, help="fixed 50+20 JSONL eval file")
    parser.add_argument("--eval-endpoint", default="http://127.0.0.1:8093/v1/chat/completions",
                        help="candidate llama-server endpoint for evaluation")
    parser.add_argument("--outtype", default="q8_0")
    parser.add_argument("--core-url", default=os.environ.get("MADAR_CORE_URL", "http://127.0.0.1:8095"),
                        help="Rust core base URL for the idle-gate check (or MADAR_CORE_URL)")
    args = parser.parse_args(argv)

    match = TAG_PATTERN.match(args.version_tag)
    if not match:
        print("version tag must match madar-vNNN-YYYYMMDD", file=sys.stderr)
        return 2
    try:
        datetime.strptime(match.group(2), "%Y%m%d")
    except ValueError:
        print("version tag has an invalid calendar date", file=sys.stderr)
        return 2

    job_dir = Path(args.job_dir).resolve()
    template = Path(args.config) if args.config else ROOT / "configs" / f"{args.track}.yaml"
    for required in ("train.jsonl", "eval.jsonl", "dataset_info.json"):
        if not (job_dir / required).is_file():
            print(f"job directory is missing {required}: {job_dir}", file=sys.stderr)
            return 2
    if not template.is_file():
        print(f"config template not found: {template}", file=sys.stderr)
        return 2

    safetensors_dir = ROOT / "safetensors" / args.version_tag
    gguf_path = ROOT / "gguf" / f"{args.version_tag}.gguf"
    manifest_path = ROOT / "artifacts" / f"{args.version_tag}.json"
    for existing in (safetensors_dir, gguf_path, manifest_path):
        if existing.exists():
            print(f"refusing to overwrite existing artifact: {existing}", file=sys.stderr)
            return 2

    train_exe = args.train_exe or "llamafactory-cli"
    if shutil.which(train_exe) is None and not Path(train_exe).is_file():
        print(f"training executable not found: {train_exe}", file=sys.stderr)
        return 2

    info = json.loads((job_dir / "dataset_info.json").read_text(encoding="utf-8"))
    if info.get("track") not in (None, args.track):
        print(f"dataset export track {info.get('track')!r} does not match {args.track!r}", file=sys.stderr)
        return 2

    try:
        check_core_gate(args.track, args.core_url)
        check_gpu_idle()
        config_path = effective_config(template, job_dir, safetensors_dir)
        log_path = job_dir / "run.log"
        with open(log_path, "ab") as log:
            run_logged([train_exe, "train", config_path], log)
            model_dir = safetensors_dir
            if args.track == "nightly_experience":
                merged_dir = job_dir / "merged"
                base_model = config_value(template, "model_name_or_path", "Qwen/Qwen3.5-9B")
                run_logged([train_exe, "export",
                            "--model_name_or_path", base_model,
                            "--adapter_name_or_path", safetensors_dir,
                            "--template", "qwen",
                            "--finetuning_type", "lora",
                            "--export_dir", merged_dir,
                            "--export_size", "5"], log)
                model_dir = merged_dir
            run_logged([sys.executable, ROOT / "scripts" / "convert_gguf.py",
                        "--converter", args.converter,
                        "--model-dir", model_dir,
                        "--output", gguf_path,
                        "--outtype", args.outtype], log)
            run_logged([sys.executable, ROOT / "scripts" / "evaluate.py",
                        "--eval-file", args.eval_file,
                        "--endpoint", args.eval_endpoint,
                        "--version-tag", args.version_tag,
                        "--output", job_dir / "evaluation.json"], log)
    except (OSError, RuntimeError) as exc:
        print(f"training job failed: {exc}", file=sys.stderr)
        return 1

    weights_files = sorted(safetensors_dir.rglob("*.safetensors")) if safetensors_dir.exists() else []
    if not weights_files:
        print("training produced no .safetensors files", file=sys.stderr)
        return 1
    report = json.loads((job_dir / "evaluation.json").read_text(encoding="utf-8"))
    stats_path = job_dir / "export_stats.json"
    export_stats = json.loads(stats_path.read_text(encoding="utf-8")) if stats_path.is_file() else None
    dataset_files = ("train.jsonl", "eval.jsonl", "dataset_info.json") + (("export_stats.json",) if export_stats else ())
    manifest = {
        "version_tag": args.version_tag,
        "track": args.track,
        "status": "completed",
        "dataset": {name: {"sha256": sha256_file(job_dir / name), "bytes": (job_dir / name).stat().st_size}
                    for name in dataset_files},
        "export_stats": export_stats,
        "config_sha256": sha256_file(config_path),
        "weights": [{"path": str(path.relative_to(REPO)), "sha256": sha256_file(path),
                     "bytes": path.stat().st_size} for path in weights_files],
        "gguf": {"path": str(gguf_path.relative_to(REPO)), "sha256": sha256_file(gguf_path),
                 "bytes": gguf_path.stat().st_size},
        "evaluation": report,
        "note": "Registration in model_registry and promotion remain governed Rust-core operations; nothing here switches the chat model.",
    }
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"manifest written: {manifest_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
