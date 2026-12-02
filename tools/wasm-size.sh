#!/usr/bin/env bash
# What the browser downloads, and the ceiling it may not cross.
#
# The size of these two files is a user-visible property of the product: the page is
# useless until the linter has arrived, and a visitor on a phone is paying for it. It is
# also the property most easily lost by accident — one convenient dependency, and the
# module doubles with nothing to say so. So it is measured, printed, and bounded.
#
# The budgets are the gzipped transfer size, which is what actually crosses, set a few
# per cent above it: today recite has about 24 KiB of headroom and recite_pdf about 34.
# That is deliberately tight — enough that ordinary churn does not trip it, little enough
# that one convenient dependency does. Raising one is a decision; making it here, in a
# diff, is the point. `make size` prints the current numbers. (The arithmetic below
# divides by 1024, so the column is really KiB.)
set -euo pipefail
cd "$(dirname "$0")/.."

# module : budget in KB, gzipped
# The linter's budget went from 910 to 1000 KB with recite-connect: the Google Drive and
# Microsoft 365 protocol — link parsing, the request builders, the JSON readers for two
# APIs' answers, and the serde derives that let the page hand entries back — measured at
# about 70 KB gzipped. It is the same code the command line runs, which is the point.
# And from 1000 to 1030: the same module measured 1001 KB on rustc 1.94 before anything
# else changed, so the headroom the 1000 was set with had already gone to the toolchain;
# the linear grouping of findings under their citations in crates/recite-wasm/src/project.rs
# — a sweep and a set where there were nested scans — is the other 7 KB.
# And from 1030 to 1060, at 1036 KB measured: the page reads what the eyecite benchmark
# (bench/eyecite) found it missing — session laws, the Federal and Congressional
# registers and their short forms, English regnal and Canadian acts, Id. after a
# parenthesis or a footnote number, parallels in brackets, older reporter spellings, a
# case name or citation cut by a PDF page break, code sections with colons — and no
# longer panics on a section symbol that ends a paragraph. The listing that benchmark
# added (`recite --citations`) is the command line's and none of it reaches the page.
# And from 1060 to 1120, at 1095 KB measured: the fixes from checking the rules against
# the ALWD Guide's eighth edition. No dependency was added; the weight is the rules and
# tables themselves — Appendix 4's court names and Appendix 1's courts, the courts each
# regional reporter carries, public domain and database forms, the table of authorities'
# history and enacted-law order, and the case-name, short-form and signal readings —
# spread across the core, none of it more than about 6 KB.
BUDGETS="recite:1120 recite_pdf:600"

status=0
printf '%-12s %12s %12s %12s\n' module raw gzipped budget
printf '%-12s %12s %12s %12s\n' ------ --- ------- ------

for entry in $BUDGETS; do
  name="${entry%%:*}"
  budget="${entry##*:}"
  case "$name" in
    recite)     dir=web/public/pkg ;;
    recite_pdf) dir=web/public/pkg/pdf ;;
  esac

  file=""
  for candidate in "$dir/${name}_bg."*.wasm; do
    [ -f "$candidate" ] && { file="$candidate"; break; }
  done
  if [ -z "$file" ]; then
    echo "$dir holds no ${name} module; run ./web/build.sh" >&2
    exit 2
  fi

  raw=$(wc -c < "$file" | tr -d ' ')
  gz=$(gzip -9 -c "$file" | wc -c | tr -d ' ')
  raw_kb=$((raw / 1024))
  gz_kb=$((gz / 1024))

  over=""
  if [ "$gz_kb" -gt "$budget" ]; then
    over="  OVER"
    status=1
  fi
  printf '%-12s %9s KB %9s KB %9s KB%s\n' "$name" "$raw_kb" "$gz_kb" "$budget" "$over"
done

if [ "$status" -ne 0 ]; then
  echo >&2
  echo "A module is over its budget. Either find the weight -- \`cargo tree -p recite-wasm\`" >&2
  echo "and \`twiggy top\` are the usual first two questions -- or raise the budget in" >&2
  echo "tools/wasm-size.sh and say in the commit message what the page gained for it." >&2
fi
exit "$status"
