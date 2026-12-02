#!/usr/bin/env python3
"""Compare two criterion baselines and fail on a regression.

The `bench` job in CI runs `cargo bench --bench lint` twice on the same runner: once on
the commit a change is measured against, saved as the baseline `base`, and once on the
change itself, saved as `head`. This reads the two sets of estimates criterion wrote under
`target/criterion/` and answers one question per benchmark: did it get slower?

A hosted runner is noisy, so the answer has to be conservative in a particular way. Two
things must both hold before a benchmark counts as a regression:

  * the head median is more than THRESHOLD slower than the base median; and
  * the two 95% confidence intervals do not overlap, so the difference is not the runner
    changing its mind between the two runs.

The first alone flags noise on a loaded machine; the second alone flags a real but
one-per-cent change that nobody should have to explain. Together they catch what this
guard is for -- the change that makes a phase several times slower -- and stay quiet for
the rest. (An algorithmic regression, the kind that turns a long paragraph quadratic,
shows up as an order of magnitude and is the reason tests/performance.rs also exists.)

Both runs measure their own commit's benchmark file, so a benchmark present on only one
side is reported and skipped rather than compared.

    tools/bench-compare.py [--criterion-dir target/criterion]
                           [--base base] [--head head]
                           [--threshold 0.25]

Writes a table to stdout and, in CI, to the job summary. Exits 1 on a regression.
"""

import argparse
import json
import os
import sys
from pathlib import Path


def load(path: Path) -> dict:
    with path.open() as f:
        return json.load(f)


def find_benchmarks(criterion_dir: Path, baseline: str) -> dict[str, Path]:
    """Every benchmark directory holding an `estimates.json` for `baseline`, by id."""
    found = {}
    for estimates in criterion_dir.rglob(f"{baseline}/estimates.json"):
        bench_dir = estimates.parent.parent
        meta = bench_dir / baseline / "benchmark.json"
        if meta.is_file():
            bench_id = load(meta).get("full_id") or str(bench_dir.relative_to(criterion_dir))
        else:
            bench_id = str(bench_dir.relative_to(criterion_dir))
        found[bench_id] = estimates
    return found


def fmt_time(ns: float) -> str:
    for unit, scale in (("s", 1e9), ("ms", 1e6), ("µs", 1e3)):
        if ns >= scale:
            return f"{ns / scale:.3g} {unit}"
    return f"{ns:.3g} ns"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n", 1)[0])
    ap.add_argument("--criterion-dir", default="target/criterion", type=Path)
    ap.add_argument("--base", default="base", help="criterion baseline name for the old commit")
    ap.add_argument("--head", default="head", help="criterion baseline name for the new commit")
    ap.add_argument(
        "--threshold",
        type=float,
        default=float(os.environ.get("RECITE_BENCH_THRESHOLD", "0.25")),
        help="fraction slower that counts as a regression (default 0.25, or RECITE_BENCH_THRESHOLD)",
    )
    args = ap.parse_args()

    if not args.criterion_dir.is_dir():
        print(f"{args.criterion_dir} does not exist; run cargo bench first", file=sys.stderr)
        return 2

    base = find_benchmarks(args.criterion_dir, args.base)
    head = find_benchmarks(args.criterion_dir, args.head)
    if not base or not head:
        print(
            f"no benchmarks found for baseline {args.base!r} ({len(base)}) "
            f"and {args.head!r} ({len(head)}) under {args.criterion_dir}",
            file=sys.stderr,
        )
        return 2

    rows = []
    regressions = []
    for bench_id in sorted(base.keys() | head.keys()):
        if bench_id not in base:
            rows.append((bench_id, "", "", "", "new"))
            continue
        if bench_id not in head:
            rows.append((bench_id, "", "", "", "removed"))
            continue

        b = load(base[bench_id])["median"]
        h = load(head[bench_id])["median"]
        b_med, h_med = b["point_estimate"], h["point_estimate"]
        ratio = h_med / b_med if b_med else float("inf")
        change = f"{(ratio - 1) * 100:+.1f}%"

        b_hi = b["confidence_interval"]["upper_bound"]
        h_lo = h["confidence_interval"]["lower_bound"]
        distinct = h_lo > b_hi

        if ratio > 1 + args.threshold and distinct:
            verdict = "REGRESSION"
            regressions.append(bench_id)
        elif ratio > 1 + args.threshold:
            verdict = "slower, within noise"
        elif ratio < 1 / (1 + args.threshold):
            verdict = "faster"
        else:
            verdict = "ok"
        rows.append((bench_id, fmt_time(b_med), fmt_time(h_med), change, verdict))

    header = ("benchmark", args.base, args.head, "change", "verdict")
    widths = [max(len(str(r[i])) for r in rows + [header]) for i in range(5)]
    lines = [
        "  ".join(str(c).ljust(w) for c, w in zip(header, widths)),
        "  ".join("-" * w for w in widths),
    ]
    lines += ["  ".join(str(c).ljust(w) for c, w in zip(r, widths)) for r in rows]
    print("\n".join(lines))

    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a") as f:
            f.write(f"## Benchmarks: `{args.head}` against `{args.base}`\n\n")
            f.write("| " + " | ".join(header) + " |\n")
            f.write("|" + "|".join("---" for _ in header) + "|\n")
            for r in rows:
                f.write("| " + " | ".join(f"`{r[0]}`" if i == 0 else str(c) for i, c in enumerate(r)) + " |\n")
            f.write("\n")

    if regressions:
        print(
            f"\n{len(regressions)} benchmark(s) more than {args.threshold:.0%} slower than "
            f"{args.base!r}, outside the confidence interval:",
            file=sys.stderr,
        )
        for bench_id in regressions:
            print(f"  {bench_id}", file=sys.stderr)
        print(
            "\nIf the change is meant to cost this, say so in the pull request; the guard is "
            "for the ones that are not.",
            file=sys.stderr,
        )
        return 1

    print(f"\nbench: ok ({len(rows)} benchmarks, none more than {args.threshold:.0%} slower)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
