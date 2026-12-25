#!/usr/bin/env python3
"""Fixed-set evaluator for Madar-LLM v2 candidate models.

Reads the owner's fixed eval file (exactly 50 `eval` questions + 20
`reasoning` questions), calls an OpenAI-compatible candidate endpoint
(a separately started llama-server), and writes a provenance report:
global eval/reasoning scores, per-language scores, evaluator id and the
SHA-256 of the exact eval file. The report is the only accepted source
for `model_registry` evaluation columns — scores are never hand-typed.

Eval file schema (JSONL, one object per line):
  {"id": "...", "kind": "eval"|"reasoning", "language": "fa-AF"|"en"|"ar",
   "question": "...", "reference_answer": "...",
   "required_terms": ["...", ...]}   # optional; falls back to token F1
"""
import argparse
import collections
import hashlib
import json
import re
import sys
import unicodedata
import urllib.error
import urllib.request
from pathlib import Path

EVALUATOR_ID = "madar-evaluator/1.0"
EXPECTED = {"eval": 50, "reasoning": 20}
LANGUAGES = ("fa-AF", "en", "ar")
DIACRITICS = re.compile(r"[\u064b-\u0652\u0670\u0640]")
TOKEN = re.compile(r"[^\W_]+", re.UNICODE)


def normalize_tokens(text):
    text = unicodedata.normalize("NFKC", text or "")
    text = DIACRITICS.sub("", text)
    text = text.replace("\u064a", "\u06cc").replace("\u0643", "\u06a9")
    return TOKEN.findall(text.lower())


def score_answer(answer, reference, required_terms):
    """Return a 0..1 score: required-term recall, else reference token F1."""
    if required_terms:
        answer_text = " ".join(normalize_tokens(answer))
        hits = 0
        for term in required_terms:
            term_text = " ".join(normalize_tokens(term))
            if term_text and term_text in answer_text:
                hits += 1
        return hits / len(required_terms)
    answer_tokens = collections.Counter(normalize_tokens(answer))
    reference_tokens = collections.Counter(normalize_tokens(reference))
    overlap = sum((answer_tokens & reference_tokens).values())
    if not answer_tokens or not reference_tokens:
        return 0.0
    precision = overlap / sum(answer_tokens.values())
    recall = overlap / sum(reference_tokens.values())
    if precision + recall == 0:
        return 0.0
    return 2 * precision * recall / (precision + recall)


def load_eval_file(path):
    rows = []
    counts = collections.Counter()
    seen_ids = set()
    languages = set()
    for line_number, line in enumerate(Path(path).read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError as exc:
            raise ValueError(f"line {line_number}: invalid JSON: {exc}") from exc
        for field in ("id", "kind", "language", "question", "reference_answer"):
            if not str(row.get(field, "")).strip():
                raise ValueError(f"line {line_number}: missing {field}")
        if row["kind"] not in EXPECTED:
            raise ValueError(f"line {line_number}: kind must be eval or reasoning")
        if row["language"] not in LANGUAGES:
            raise ValueError(f"line {line_number}: language must be one of {LANGUAGES}")
        if row["id"] in seen_ids:
            raise ValueError(f"line {line_number}: duplicate id {row['id']!r}")
        seen_ids.add(row["id"])
        counts[row["kind"]] += 1
        languages.add(row["language"])
        rows.append(row)
    if dict(counts) != EXPECTED:
        raise ValueError(f"fixed eval set must contain exactly {EXPECTED}, got {dict(counts)}")
    if languages != set(LANGUAGES):
        raise ValueError(f"fixed eval set must cover all languages {LANGUAGES}, got {sorted(languages)}")
    return rows


def call_candidate(endpoint, version_tag, question, timeout):
    payload = {
        "model": version_tag,
        "messages": [{"role": "user", "content": question}],
        "temperature": 0,
        "max_tokens": 512,
    }
    req = urllib.request.Request(
        endpoint,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        data = json.loads(resp.read().decode("utf-8", errors="replace"))
    choices = data.get("choices") or []
    if not choices:
        raise ValueError("candidate endpoint returned no choices")
    message = choices[0].get("message") or {}
    return message.get("content") or choices[0].get("text") or ""


def mean_ppm(values):
    if not values:
        return None
    return int(round(sum(values) / len(values) * 1_000_000))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--eval-file", required=True, help="fixed 50+20 JSONL eval file")
    parser.add_argument("--endpoint", default="http://127.0.0.1:8093/v1/chat/completions",
                        help="OpenAI-compatible endpoint of the candidate llama-server")
    parser.add_argument("--version-tag", required=True, help="candidate madar-vNNN-YYYYMMDD tag")
    parser.add_argument("--output", required=True, help="report path (must not exist)")
    parser.add_argument("--evaluator-id", default=EVALUATOR_ID)
    parser.add_argument("--timeout", type=int, default=120)
    args = parser.parse_args(argv)

    output_path = Path(args.output)
    if output_path.exists():
        print(f"refusing to overwrite evaluation report: {output_path}", file=sys.stderr)
        return 2
    try:
        rows = load_eval_file(args.eval_file)
    except (OSError, ValueError) as exc:
        print(f"invalid eval file: {exc}", file=sys.stderr)
        return 2
    eval_digest = hashlib.sha256(Path(args.eval_file).read_bytes()).hexdigest()

    scored = {"eval": [], "reasoning": []}
    by_language = {kind: {lang: [] for lang in LANGUAGES} for kind in EXPECTED}
    for row in rows:
        try:
            answer = call_candidate(args.endpoint, args.version_tag, row["question"], args.timeout)
        except (OSError, urllib.error.URLError, ValueError, json.JSONDecodeError) as exc:
            print(f"candidate call failed for {row['id']}: {exc}", file=sys.stderr)
            return 1
        value = score_answer(answer, row["reference_answer"], row.get("required_terms") or [])
        scored[row["kind"]].append(value)
        by_language[row["kind"]][row["language"]].append(value)

    def lang_scores(kind):
        return {lang: mean_ppm(by_language[kind][lang]) for lang in LANGUAGES}

    report = {
        "version_tag": args.version_tag,
        "evaluator_id": args.evaluator_id,
        "eval_set_digest": eval_digest,
        "eval_score_ppm": mean_ppm(scored["eval"]),
        "reasoning_score_ppm": mean_ppm(scored["reasoning"]),
        "eval_by_lang_ppm": lang_scores("eval"),
        "reasoning_by_lang_ppm": lang_scores("reasoning"),
        "counts": {kind: len(values) for kind, values in scored.items()},
    }
    output_path.parent.mkdir(parents=True, exist_ok=True)
    output_path.write_text(json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
