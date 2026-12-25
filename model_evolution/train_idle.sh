#!/usr/bin/env bash
set -euo pipefail
[[ $# == 6 && "$1" == "--authorized-idle-job" ]] || { echo 'Usage: --authorized-idle-job TRACK TRAIN CONVERT EVALUATE JOB_DIR' >&2; exit 2; }
track=$2
case "$track" in nightly_experience|weekly_books) ;; *) exit 2;; esac
[[ -d "$6" ]] || exit 2
mem=$(nvidia-smi --query-gpu=memory.used --format=csv,noheader,nounits)
[[ -n "$mem" ]] || exit 1
while IFS= read -r line; do
  [[ "$line" =~ ^[[:space:]]*([0-9]+)[[:space:]]*$ ]] || exit 1
  (( 10#${BASH_REMATCH[1]} < 1000 )) || exit 1
done <<< "$mem"
config="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)/configs/$track.yaml"
"$3" "$config" "$6"
"$4" "$6"
"$5" "$6"
