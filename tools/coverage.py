#!/usr/bin/env python3
"""Hold each crate's line coverage to a floor that can only rise.

`cargo llvm-cov --json --summary-only` measures the whole test suite; this reads what it
wrote, adds the lines up per crate (each crate's `src/`, not its tests), and compares
them with `tools/coverage-floors.toml` -- or, for a workspace nested in the repository,
which `cargo llvm-cov` measures in a run of its own, the crates under `NAME/crates/`
against `NAME/coverage-floors.toml`:

  * a crate below its floor fails: something lost its tests;
  * a crate more than RAISE points above its floor fails too, and says what to raise the
    floor to, so a change that adds coverage keeps it by moving the floor in the same
    diff. The slack is for rounding and for the property tests, whose random inputs
    move recite-core by about a hundredth of a point between runs, not for anything a
    change does on purpose;
  * a crate with no floor, or a floor for a crate that is not there, fails, so the file
    stays the list of crates.

    tools/coverage.py check target/coverage.json    # CI's `test` job, and `make coverage`
    tools/coverage.py raise target/coverage.json    # rewrite every floor that may rise
    tools/coverage.py check FILE --workspace NAME   # the workspace under NAME/ instead:
                                                    # its crates, its floors (`raise` too)

Like the repository's other checks, it proves itself first, against measurements whose
answers are known, and fails if it gets any of them wrong.
"""

import json
import math
import os
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# How far above its floor a crate may measure before the floor must be raised, in
# percentage points. A floor is raised to the measurement less half a point, rounded down.
RAISE = 1.5

CRATE_SOURCE = re.compile(r"^crates/([^/]+)/src/")


def locate(name, root=ROOT):
    """Where a workspace's crates and floors are, as `(root, floors)`: the repository's
    own crates under `crates/` with the floors in `tools/`; a nested workspace's, named
    by its directory, under `NAME/crates/` with the floors beside them. None for a name
    that is not a plain directory name."""
    if name is None:
        return root, root / "tools" / "coverage-floors.toml"
    if not name or name in (".", "..") or Path(name).name != name:
        return None
    return root / name, root / name / "coverage-floors.toml"


def parse(argv):
    """`check FILE` or `raise FILE`, with `--workspace NAME` or `--workspace=NAME` at most
    once, anywhere after the script's name, as `(command, file, name)`; None when the
    arguments are not that."""
    command, name = [], None
    args = list(argv[1:])
    while args:
        arg = args.pop(0)
        if arg == "--workspace" or arg.startswith("--workspace="):
            if name is not None:
                return None
            if arg == "--workspace":
                if not args:
                    return None
                arg += "=" + args.pop(0)
            name = arg[len("--workspace="):]
        else:
            command.append(arg)
    if len(command) != 2 or command[0] not in ("check", "raise"):
        return None
    return command[0], command[1], name


def per_crate(export, root):
    """Line coverage per workspace crate under `root`, from an llvm-cov JSON export. A
    file outside a crate's `src/` — a test, a benchmark, a dependency — is not counted."""
    root = str(root).replace(os.sep, "/").rstrip("/") + "/"
    totals = {}
    for data in export.get("data", []):
        for f in data.get("files", []):
            name = f["filename"].replace(os.sep, "/")
            m = CRATE_SOURCE.match(name[len(root):]) if name.startswith(root) else None
            if not m:
                continue
            lines = f["summary"]["lines"]
            covered, count = totals.get(m.group(1), (0, 0))
            totals[m.group(1)] = (covered + lines["covered"], count + lines["count"])
    return {
        crate: 100.0 * covered / count if count else 100.0
        for crate, (covered, count) in totals.items()
    }


def raised(measured):
    """The floor a measurement supports: half a point under it, rounded down, except
    that a crate with every line covered is held there."""
    if measured >= 100.0:
        return 100
    return max(0, math.floor(measured - 0.5))


def judge(measured, floors):
    """The problems, as (crate, message) pairs; empty when every floor holds."""
    problems = []
    for crate in sorted(set(measured) | set(floors)):
        if crate not in floors:
            problems.append((crate, f"measured {measured[crate]:.1f}% and has no floor; "
                                    f"add `{crate} = {raised(measured[crate])}`"))
        elif crate not in measured:
            problems.append((crate, "has a floor and was not measured; remove it"))
        elif measured[crate] < floors[crate]:
            problems.append((crate, f"{measured[crate]:.1f}% is below its floor of "
                                    f"{floors[crate]}%"))
        elif measured[crate] >= floors[crate] + RAISE:
            problems.append((crate, f"{measured[crate]:.1f}% is well above its floor of "
                                    f"{floors[crate]}%; raise it to {raised(measured[crate])}"))
    return problems


def table(measured, floors):
    rows = ["| Crate | Lines covered | Floor |", "|---|---|---|"]
    for crate in sorted(set(measured) | set(floors)):
        got = f"{measured[crate]:.1f}%" if crate in measured else "—"
        floor = f"{floors[crate]}%" if crate in floors else "—"
        rows.append(f"| `{crate}` | {got} | {floor} |")
    return "\n".join(rows)


def self_test():
    """The rules above, against measurements whose answers are known."""
    export = {"data": [{"files": [
        {"filename": "/w/crates/a/src/lib.rs", "summary": {"lines": {"count": 100, "covered": 90}}},
        {"filename": "/w/crates/a/src/x/y.rs", "summary": {"lines": {"count": 100, "covered": 80}}},
        {"filename": "/w/crates/a/tests/t.rs", "summary": {"lines": {"count": 100, "covered": 0}}},
        {"filename": "/w/crates/b/src/lib.rs", "summary": {"lines": {"count": 10, "covered": 10}}},
        {"filename": "/home/x/.cargo/registry/src/crates/z/src/lib.rs",
         "summary": {"lines": {"count": 10, "covered": 0}}},
        {"filename": "/w2/crates/z/src/lib.rs", "summary": {"lines": {"count": 10, "covered": 0}}},
        {"filename": "/w/nested/crates/s/src/lib.rs",
         "summary": {"lines": {"count": 10, "covered": 5}}},
    ]}]}
    failures = []
    m = per_crate(export, "/w")
    if m != {"a": 85.0, "b": 100.0}:
        failures.append(f"per_crate added up {m}")
    # A nested workspace is measured on its own: its crates and no others, and the
    # repository's crates -- which its export holds too, as path dependencies -- are not
    # charged to it.
    nested = per_crate(export, "/w/nested")
    if nested != {"s": 50.0}:
        failures.append(f"per_crate added the nested workspace up as {nested}")
    cases = [
        ({"a": 85, "b": 99}, []),                      # both hold
        ({"a": 84, "b": 99}, []),                      # 85 is within the slack of 84
        ({"a": 86, "b": 99}, ["a"]),                   # below
        ({"a": 83, "b": 99}, ["a"]),                   # 85 >= 83 + 1.5: raise to 84
        ({"a": 85}, ["b"]),                            # no floor
        ({"a": 85, "b": 99, "c": 50}, ["c"]),          # a floor for nothing
    ]
    for floors, want in cases:
        got = [crate for crate, _ in judge(m, floors)]
        if got != want:
            failures.append(f"with floors {floors}: flagged {got}, expected {want}")
    if raised(85.0) != 84 or raised(99.9) != 99 or raised(0.2) != 0 or raised(100.0) != 100:
        failures.append("raised() rounds wrongly")
    w = Path("/w")
    places = [
        (None, (w, w / "tools" / "coverage-floors.toml")),
        ("nested", (w / "nested", w / "nested" / "coverage-floors.toml")),
        ("", None), (".", None), ("..", None), ("a/b", None), ("../nested", None),
    ]
    for name, want in places:
        if locate(name, w) != want:
            failures.append(f"locate({name!r}) gave {locate(name, w)}, expected {want}")
    arguments = [
        (["check", "c.json"], ("check", "c.json", None)),
        (["raise", "c.json"], ("raise", "c.json", None)),
        (["check", "c.json", "--workspace", "nested"], ("check", "c.json", "nested")),
        (["--workspace=nested", "raise", "c.json"], ("raise", "c.json", "nested")),
        (["check"], None),                                   # no file
        (["verify", "c.json"], None),                        # no such command
        (["check", "c.json", "extra"], None),
        (["check", "c.json", "--workspace"], None),          # no name
        (["check", "c.json", "--workspace", "a", "--workspace=b"], None),
        (["check", "--workspace", "c.json"], None),          # the name ate the file
    ]
    for args, want in arguments:
        if parse(["coverage.py"] + args) != want:
            failures.append(f"parse({args}) gave {parse(['coverage.py'] + args)}, expected {want}")
    return failures


def main(argv):
    failures = self_test()
    if failures:
        print("tools/coverage.py no longer checks what it claims to:", file=sys.stderr)
        for f in failures:
            print(f"  {f}", file=sys.stderr)
        return 1
    parsed = parse(argv)
    where = locate(parsed[2]) if parsed else None
    if where is None:
        usage = next(p for p in __doc__.split("\n\n") if "coverage.py check" in p)
        print(usage, file=sys.stderr)
        return 2
    command, measurement, name = parsed
    root, floors_file = where
    if not floors_file.is_file():
        print(f"coverage: no workspace {name!r} here: {floors_file.relative_to(ROOT)} "
              "does not exist", file=sys.stderr)
        return 2

    export = json.loads(Path(measurement).read_text(encoding="utf-8"))
    measured = per_crate(export, root)
    floors = tomllib.loads(floors_file.read_text(encoding="utf-8"))["floors"]

    summary = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary:
        with open(summary, "a", encoding="utf-8") as out:
            heading = "### Line coverage" + (f" ({name})" if name else "")
            out.write(heading + "\n\n" + table(measured, floors) + "\n")

    if command == "raise":
        text = floors_file.read_text(encoding="utf-8")
        for crate, value in measured.items():
            if crate in floors and raised(value) > floors[crate]:
                # Anything after the number, a comment giving a reason say, is kept.
                text = re.sub(rf"(?m)^({re.escape(crate)}\s*=\s*)\d+", rf"\g<1>{raised(value)}",
                              text)
        floors_file.write_text(text, encoding="utf-8")
        floors = tomllib.loads(text)["floors"]

    print(table(measured, floors))
    problems = judge(measured, floors)
    if problems:
        print(file=sys.stderr)
        for crate, message in problems:
            print(f"coverage: {crate}: {message}", file=sys.stderr)
        option = f" --workspace {name}" if name else ""
        print(f"  The floors are in {floors_file.relative_to(ROOT)}; "
              f"`tools/coverage.py raise FILE{option}` moves every one that may rise.",
              file=sys.stderr)
        return 1
    print("coverage: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
