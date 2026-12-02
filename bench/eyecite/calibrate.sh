#!/bin/bash
# calibrate.sh BULK RESULTS_DIR RECITE PYTHON
#
# Time each tool on a fixed sample and append the result, tagged with this boot, to
# RESULTS_DIR/calib.jsonl (recite: three runs of `--citations -j1` over the first 20,000
# opinions of shard 0) and RESULTS_DIR/calib-eyecite.jsonl (eyecite with Hyperscan, one
# worker, on the first 1,500). A cloud machine can be replaced by another of the same
# model that is a quarter faster or slower; make_poster.py scales every throughput row
# measured on another boot to the reference boot by these.
set -euo pipefail
BULK=$1; R=$2; RECITE=$3; PY=$4
HERE=$(cd "$(dirname "$0")" && pwd)
C=$R/calib-sample
if [ ! -f "$C/.done" ]; then
  rm -rf "$C"; mkdir -p "$C"
  python3 -I - "$BULK" "$C" <<'PY'
import gzip, json, os, sys
bulk, out = sys.argv[1], sys.argv[2]
with gzip.open(f"{bulk}/shard-000.jsonl.gz", "rt", encoding="utf-8") as f:
    for i, line in enumerate(f):
        if i >= 20000:
            break
        d = json.loads(line)
        sub = f"{out}/{i // 1000:02d}"
        os.makedirs(sub, exist_ok=True)
        with open(f"{sub}/{d['id']}.txt", "w", encoding="utf-8") as fh:
            fh.write(d["text"])
PY
  touch "$C/.done"
fi
cat "$C"/*/*.txt > /dev/null
ts=()
for _ in 1 2 3; do
  s=$(date +%s.%N); "$RECITE" --no-config --offline --citations -f json -j 1 "$C" > /dev/null; e=$(date +%s.%N)
  ts+=("$(echo "$e - $s" | bc)")
done
med=$(printf '%s\n' "${ts[@]}" | sort -n | sed -n 2p)
echo "{\"boot\": \"$(cat /proc/sys/kernel/random/boot_id)\", \"date\": \"$(date -u +%FT%TZ)\", \"runs_s\": [${ts[0]}, ${ts[1]}, ${ts[2]}], \"median_s\": $med}" >> "$R/calib.jsonl"
echo "recite calibration: median ${med}s (runs ${ts[*]})"
"$PY" -I "$HERE/throughput.py" eyecite "$BULK" "$R/calib-eyecite.jsonl" --shards 0 --workers 1 \
  --tokenizer hyperscan --limit 1500 --label calib 2>&1 | tail -1
