#!/usr/bin/env bash
# From a corpus build_corpus_v3.py has fetched to the v3 gold standard's batches, ready
# to annotate: finalize, verify and publish the corpus; the whole-corpus run's brief
# shards; the stratified gold documents; both tools over them; the alignment; the items;
# and two blind sets of batches, one per reading.
#
#   build_gold_v3.sh CORPUS WORK RECITE EYECITE_PYTHON [EXCLUDE] [COURTS]
#
# CORPUS is build_corpus_v3.py's OUT. WORK is where the run, the gold documents and the
# tools' output go. RECITE is the baseline binary, built at the commit being released.
# EYECITE_PYTHON is a Python with eyecite 2.7.8 and hyperscan. EXCLUDE is the list of
# documents an earlier benchmark read; COURTS is CourtListener's courts dump. Every step
# leaves its output in place, and the whole-corpus run skips the shards it has.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
corpus=$1 work=$2 recite=$3 py=$4 exclude=${5:-} courts=${6:-}
gold="$here/gold-v3"

python3 -I "$here/build_corpus_v3.py" "$corpus" finalize ${exclude:+--exclude "$exclude"}
python3 -I "$here/build_corpus_v3.py" "$corpus" verify
python3 -I "$here/build_corpus_v3.py" "$corpus" publish

"$py" -I "$here/run_all.py" "$corpus" "$work/whole" --recite "$recite" --workers 6
python3 -I "$here/select_gold.py" "$corpus" "$work/whole" "$work/gold-corpus" ${courts:+--courts "$courts"} \
  --write-list "$gold/documents.jsonl"

"$recite" --citations -f json --no-config --offline "$work/gold-corpus/docs" > "$work/recite.json"
"$py" -I "$here/run_eyecite.py" "$work/gold-corpus" "$work/eyecite.jsonl" --clean --tokenizer hyperscan
python3 -I "$here/align.py" "$work/gold-corpus" "$work/recite.json" "$work/eyecite.jsonl" "$work/aligned.json"

python3 -I "$here/make_items.py" "$work/gold-corpus" "$work/aligned.json" "$gold/items" \
  --agree 2500 --fields 2500 --url 300 --sweep 400
mkdir -p "$gold/resolve"
python3 -I "$here/make_resolve.py" "$work/gold-corpus" "$work/aligned.json" "$gold/resolve/items.jsonl" \
  --id 400 --short 400 --supra 200

# Two full readings, each item in both, grouped and ordered differently.
python3 -I "$here/make_batches.py" "$gold/items" "$work/batches/a" --double 0
python3 -I "$here/make_batches.py" "$gold/items" "$work/batches/b" --double 0 --seed 20261130
# And the short-form items, read twice the same way.
python3 -I "$here/make_batches.py" "$gold/resolve" "$work/batches/ra" --double 0
python3 -I "$here/make_batches.py" "$gold/resolve" "$work/batches/rb" --double 0 --seed 20261130
echo "gold: items in $gold/items and $gold/resolve, batches in $work/batches/{a,b,ra,rb}"
