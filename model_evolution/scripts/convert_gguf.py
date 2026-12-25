#!/usr/bin/env python3
"""Convert a Hugging Face model directory to GGUF via llama.cpp.

Thin, fail-closed wrapper around llama.cpp's `convert_hf_to_gguf.py`:
the converter and the model directory must exist, the output must not
already exist, and a successful run must produce a non-empty GGUF file.
"""
import argparse
import subprocess
import sys
from pathlib import Path


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--converter", required=True, help="path to llama.cpp convert_hf_to_gguf.py")
    parser.add_argument("--model-dir", required=True, help="HF model directory (full weights)")
    parser.add_argument("--output", required=True, help="output .gguf path (must not exist)")
    parser.add_argument("--outtype", default="q8_0",
                        choices=("f32", "f16", "bf16", "q8_0", "q4_0", "auto"))
    args = parser.parse_args(argv)

    converter = Path(args.converter)
    model_dir = Path(args.model_dir)
    output = Path(args.output)
    if not converter.is_file():
        print(f"converter not found: {converter}", file=sys.stderr)
        return 2
    if not model_dir.is_dir():
        print(f"model directory not found: {model_dir}", file=sys.stderr)
        return 2
    if output.exists():
        print(f"refusing to overwrite existing output: {output}", file=sys.stderr)
        return 2
    output.parent.mkdir(parents=True, exist_ok=True)
    command = [sys.executable, str(converter), str(model_dir),
               "--outfile", str(output), "--outtype", args.outtype]
    print("running:", " ".join(command))
    result = subprocess.run(command)
    if result.returncode != 0:
        print("conversion failed", file=sys.stderr)
        return result.returncode or 1
    if not output.is_file() or output.stat().st_size == 0:
        print(f"converter produced no output at {output}", file=sys.stderr)
        return 1
    print(f"wrote {output} ({output.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
