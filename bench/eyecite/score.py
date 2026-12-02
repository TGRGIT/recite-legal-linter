#!/usr/bin/env python3
"""Score recite and eyecite against the adjudicated gold standard.

The gold standard is built in two parts:

* every region the tools disagreed about, plus random samples of the regions they agreed
  about, was annotated blind (`GUIDELINES.md`): the annotator saw the text and a marked
  region, never the tools' output, and said what citations are there;
* every other region where both tools found the same citation with the same identity is
  taken as gold as the two tools read it ("auto"). The annotated sample of agreements
  says how often that is wrong, and it is reported.

Then, per document, each tool's citations are matched one-to-one to the gold ones by
overlap of their core spans (volume through page for a case; the whole citation
otherwise), and three things are measured:

* detection — was the citation found at all, whatever the tool called it;
* classification — did the tool call it what it is (case, statute, secondary, id,
  supra, url; and for a case, full or short);
* parts — for a citation found, are its volume, reporter, page, pinpoint, year, court
  and name (a case), or title, code and section (a statute), right.

A region annotated as a running header is excluded: neither tool is credited or charged
for what it does there.

Usage:  score.py CORPUS GOLD_DIR RECITE.json EYECITE.jsonl [--split dev|test|all] [--json OUT]
"""

import argparse
import hashlib
import json
import math
import re
import fnmatch
import sys
from collections import Counter, defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import goldfiles  # noqa: E402

import importlib.util

_spec = importlib.util.spec_from_file_location("align", Path(__file__).with_name("align.py"))
align = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(align)

CATEGORIES = ["case", "statute", "secondary", "id", "supra", "url"]
TOOL_CATEGORY = {
    "full": ("case", "full"), "short": ("case", "short"), "id": ("id", None),
    "supra": ("supra", None), "statute": ("statute", None), "journal": ("secondary", None),
    "url": ("url", None),
}


def split_of(doc_id):
    return "test" if int(hashlib.sha256(doc_id.encode()).hexdigest(), 16) % 10 < 4 else "dev"


def nrep(r):
    r = str(r or "").lower().replace("’", "'")
    return re.sub(r"[\s.']", "", r)


PUBLIC_LAW = re.compile(r"\b(?:Pub|Priv)\.?\s*L\.")


def nint(v):
    if v is None:
        return None
    m = re.search(r"\d+", str(v))
    return int(m.group()) if m else None


def npin(v):
    """The first pinpoint, as a comparable token: `164`, `*6`, `¶19`."""
    if v is None:
        return None
    s = str(v).replace("at", " ").strip()
    m = re.search(r"(\*\s*\d+|¶+\s*\d+|\d+)", s)
    return re.sub(r"\s+", "", m.group(1)).replace("¶¶", "¶") if m else None


def nsec(v):
    s = str(v or "").lower()
    s = re.sub(r"^(?:§+|sec(?:tion)?s?\.?)\s*", "", s.strip())
    m = re.match(r"[0-9a-z][0-9a-z\-–.:]*", s)
    return re.sub(r"[–]", "-", m.group(0)).rstrip(".") if m else s


def nname(v):
    s = str(v or "").lower()
    s = re.sub(r"[^a-z0-9 ]", " ", s)
    return " ".join(s.split())


def wilson(k, n, z=1.96):
    if n == 0:
        return (0.0, 0.0)
    p = k / n
    d = 1 + z * z / n
    c = (p + z * z / (2 * n)) / d
    h = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / d
    return (c - h, c + h)


# ---------------------------------------------------------------------------
# Gold
# ---------------------------------------------------------------------------

def strip_marks(ctx):
    """The excerpt without its ⟦ ⟧, and where the marked region was in it."""
    a = ctx.find("⟦")
    b = ctx.find("⟧")
    if a < 0 or b < 0:
        return ctx, None
    return ctx[:a] + ctx[a + 1:b] + ctx[b + 1:], (a, b - 1)


def locate(raw, needle, region):
    """Where `needle` is in `raw`, preferring the occurrence nearest the marked region."""
    if not needle:
        return None
    hits = [m.start() for m in re.finditer(re.escape(needle), raw)]
    if not hits:
        # Annotators sometimes normalise white space, and sometimes drop the stray comma
        # an OCR left between two parts of a citation (`32, Fed. Rep. 899` read as
        # `32 Fed. Rep. 899`); match the one loosely, then the other.
        for sep in (r"\s+", r"[\s,;:]+"):
            pat = sep.join(re.escape(p) for p in needle.split())
            found = list(re.finditer(pat, raw))
            if found:
                m = min(found, key=lambda m: abs(m.start() - (region[0] if region else 0)))
                return m.start(), m.end()
        return None
    if region:
        best = min(hits, key=lambda h: 0 if region[0] <= h + len(needle) and h <= region[1]
                   else min(abs(h - region[0]), abs(h - region[1])))
    else:
        best = hits[0]
    return best, best + len(needle)


def load_gold(gold_dir):
    items = {}
    for f in goldfiles.jsonl_files(gold_dir / "items"):
        for it in goldfiles.records(f):
            it["pool"] = f.stem
            items[it["item"]] = it
    annotations = {}
    for f in goldfiles.jsonl_files(gold_dir / "out"):
        if not fnmatch.fnmatchcase(f.name, "[bs][0-9]*.jsonl"):
            continue
        for line in goldfiles.lines(f):
            line = line.strip()
            if not line:
                continue
            try:
                a = json.loads(line)
            except json.JSONDecodeError:
                continue
            annotations.setdefault(a.get("item"), a)
    return items, annotations


def gold_records(items, annotations):
    """Gold citations per document, from the annotated items. Also returns the regions
    each item covered (so the auto gold leaves them alone) and excluded header spans."""
    gold = defaultdict(list)
    covered = defaultdict(list)
    excluded = defaultdict(list)
    unplaced = 0
    for key, it in items.items():
        a = annotations.get(key)
        if a is None:
            continue
        raw, region = strip_marks(it["context"])
        base = it["context_offset"]
        if it["pool"] != "sweep":
            covered[it["doc"]].append((it["start"], it["end"]))
        for c in a.get("citations") or []:
            cat = c.get("category")
            loc = locate(raw, c.get("text"), region)
            if loc is None:
                unplaced += 1
                continue
            s, e = base + loc[0], base + loc[1]
            if cat == "not_citation":
                excluded[it["doc"]].append((s, e))
                continue
            if cat not in CATEGORIES:
                continue
            gold[it["doc"]].append({**c, "start": s, "end": e, "source": it["pool"],
                                    "item": key})
    # The same citation may be annotated in two neighbouring items; keep one.
    for doc, gs in gold.items():
        gs.sort(key=lambda g: (g["start"], -g["end"]))
        kept = []
        for g in gs:
            if kept and g["start"] < kept[-1]["end"] and g["start"] >= kept[-1]["start"] \
                    and g["category"] == kept[-1]["category"] and g["end"] <= kept[-1]["end"] + 5:
                continue
            kept.append(g)
        gold[doc] = kept
    return gold, covered, excluded, unplaced


def auto_gold(aligned, gold, covered):
    """Agreements nobody annotated: gold as both tools read them."""
    import importlib
    mk = importlib.util.spec_from_file_location("make_items", Path(__file__).with_name("make_items.py"))
    mi = importlib.util.module_from_spec(mk)
    mk.loader.exec_module(mi)
    n = 0
    for d in aligned:
        for a, b in d["pairs"]:
            if not (a and b) or a["kind"] not in align.RECITE_KIND.values():
                continue
            if b["kind"] not in TOOL_CATEGORY or not mi.same_identity(a, b):
                continue
            s, e = a.get("core_start", a["start"]), a.get("core_end", a["end"])
            if any(cs <= s < ce or cs < e <= ce for cs, ce in covered.get(d["id"], [])):
                continue
            # Already in the gold from a sweep passage that happened to cover it.
            if any(g["start"] < e and g["end"] > s for g in gold.get(d["id"], [])):
                continue
            cat, form = TOOL_CATEGORY[a["kind"]]
            g = {"category": cat, "form": form, "start": s, "end": e, "source": "auto",
                 "volume": a.get("volume"), "reporter": a.get("reporter"),
                 "page": str(a.get("page")) if a.get("page") is not None else None,
                 "title": a.get("title"), "section": a.get("section")}
            gold[d["id"]].append(g)
            n += 1
    return n


# ---------------------------------------------------------------------------
# Matching and metrics
# ---------------------------------------------------------------------------

def core(u):
    return u.get("core_start", u["start"]), u.get("core_end", u["end"])


def match(preds, golds):
    """One-to-one, greedy by overlap."""
    cand = []
    for i, p in enumerate(preds):
        ps, pe = core(p)
        for j, g in enumerate(golds):
            ov = min(pe, g["end"]) - max(ps, g["start"])
            if ov > 0:
                cand.append((ov, i, j))
    cand.sort(reverse=True)
    used_p, used_g, pairs = set(), set(), []
    for ov, i, j in cand:
        if i in used_p or j in used_g:
            continue
        used_p.add(i)
        used_g.add(j)
        pairs.append((i, j))
    return pairs


def in_excluded(u, zones):
    s, e = core(u)
    return any(min(e, ze) - max(s, zs) > 0 for zs, ze in zones)


class Tally:
    def __init__(self):
        self.c = Counter()

    def add(self, key, ok):
        self.c[(key, "n")] += 1
        if ok:
            self.c[(key, "k")] += 1

    def rate(self, key):
        n = self.c[(key, "n")]
        return (self.c[(key, "k")] / n if n else None, n)


def evaluate(tool_units, gold, excluded, docs):
    t = Tally()
    per = defaultdict(Counter)
    for doc in docs:
        golds = gold.get(doc, [])
        preds = [p for p in tool_units.get(doc, []) if p["kind"] in TOOL_CATEGORY
                 and not in_excluded(p, excluded.get(doc, []))]
        pairs = match(preds, golds)
        mp = {i for i, _ in pairs}
        mg = {j for _, j in pairs}
        for j, g in enumerate(golds):
            cat = g["category"]
            per[cat]["gold"] += 1
            per["all"]["gold"] += 1
            if j in mg:
                per[cat]["found"] += 1
                per["all"]["found"] += 1
        for i, p in enumerate(preds):
            cat, form = TOOL_CATEGORY[p["kind"]]
            per[cat]["pred"] += 1
            per["all"]["pred"] += 1
            if i in mp:
                per[cat]["pred_ok"] += 1
                per["all"]["pred_ok"] += 1
        for i, j in pairs:
            p, g = preds[i], golds[j]
            pcat, pform = TOOL_CATEGORY[p["kind"]]
            gcat = g["category"]
            typed = pcat == gcat
            per[gcat]["typed"] += typed
            per["all"]["typed"] += typed
            per[pcat]["pred_typed"] += typed
            per["all"]["pred_typed"] += typed
            if gcat == "case" and pcat == "case" and g.get("form") in ("full", "short"):
                t.add("case form", pform == g["form"])
            if gcat == "case" and pcat == "case":
                if g.get("volume") is not None:
                    t.add("case volume", nint(p.get("volume")) == nint(g["volume"]))
                if g.get("reporter"):
                    t.add("case reporter", nrep(p.get("reporter")) == nrep(g["reporter"]))
                if g.get("form") == "full" and g.get("page") not in (None, "", "__", "___"):
                    t.add("case page", str(nint(p.get("page"))) == str(nint(g["page"])))
                if g["source"] != "auto":
                    gp = npin(g.get("pin"))
                    t.add("case pinpoint", npin(p.get("pin")) == gp)
                    gy = nint(g.get("year"))
                    t.add("case year", nint(p.get("year")) == gy)
                    if g.get("form") == "full" and g.get("name"):
                        t.add("case name", bool(p.get("name")) and names_match(p.get("name"), g["name"]))
            if gcat == "statute" and pcat == "statute" and g["source"] != "auto":
                if g.get("title"):
                    t.add("statute title", nint(p.get("title")) == nint(g["title"]))
                if g.get("section"):
                    ok = nsec(p.get("section")) == nsec(g["section"])
                    t.add("statute section", ok)
                    # A public law's "section" is its number, `104-132`, which a reader of
                    # the act's own sections misses whole; codes are kept apart from it.
                    law = PUBLIC_LAW.search(g.get("code") or "")
                    t.add("statute section, public laws" if law else "statute section, codes", ok)
    return per, t


def names_match(pred, gold):
    """A case name is right when it names the same parties: the same words, give or take
    abbreviation, `et al.` and the punctuation."""
    p, g = nname(pred), nname(gold)
    if p == g:
        return True
    pw, gw = p.split(), g.split()
    if not pw or not gw:
        return False
    # Each side's first party word and the word after `v` agree.
    def parties(ws):
        if "v" in ws:
            k = ws.index("v")
            return ws[0] if k > 0 else "", ws[k + 1] if k + 1 < len(ws) else ""
        return ws[0], ""
    return parties(pw) == parties(gw) and abs(len(pw) - len(gw)) <= 3


def prf(c):
    p = c["pred_ok"] / c["pred"] if c["pred"] else None
    r = c["found"] / c["gold"] if c["gold"] else None
    f = 2 * p * r / (p + r) if p and r else None
    pt = c["pred_typed"] / c["pred"] if c["pred"] else None
    rt = c["typed"] / c["gold"] if c["gold"] else None
    ft = 2 * pt * rt / (pt + rt) if pt and rt else None
    return p, r, f, pt, rt, ft


def resolution(gold_dir, tool_units, docs):
    """How often a tool puts a short form in the same authority as the citation it
    refers to. Only items whose referent is in the excerpt are scored."""
    items = {}
    for it in goldfiles.records(gold_dir / "resolve" / "items.jsonl"):
        items[it["item"]] = it
    answers = {}
    for f in goldfiles.jsonl_files(gold_dir / "out"):
        if not f.name.startswith("r"):
            continue
        for line in goldfiles.lines(f):
            try:
                a = json.loads(line)
            except json.JSONDecodeError:
                continue
            answers[a["item"]] = a
    t = Tally()
    for key, it in items.items():
        a = answers.get(key)
        if not a or not a.get("referent") or it["doc"] not in docs:
            continue
        raw, region = strip_marks(it["context"])
        loc = locate(raw, a["referent"], (0, region[0]) if region else None)
        if loc is None:
            continue
        rs, re_ = it["context_offset"] + loc[0], it["context_offset"] + loc[1]
        units = tool_units.get(it["doc"], [])
        short = [u for u in units if u["start"] < it["end"] and u["end"] > it["start"]
                 and u["kind"] in ("id", "short", "supra", "full")]
        ok = False
        if short and short[0].get("authority") is not None:
            group = short[0]["authority"]
            ok = any(u.get("authority") == group and u is not short[0]
                     and core(u)[0] < re_ and core(u)[1] > rs for u in units)
        t.add(f"resolve {it['kind']}", ok)
        t.add("resolve all", ok)
    return t


def agreement(items, annotations):
    """Agreement between two annotators who read the same region independently: the
    share of duplicated items where both found the same citations (by core text and
    category), and Cohen's kappa on whether the region holds a citation at all."""
    same = n = 0
    both = only_a = only_b = neither = 0
    for key, a in annotations.items():
        if not key or not key.endswith("~2"):
            continue
        # The first reader's own answer is kept as `ITEM~1` where the gold standard is
        # merged from several readings (v3); `ITEM` itself is then the merged answer,
        # which often is the second reading, and would flatter the agreement.
        b = annotations.get(key[:-2] + "~1", annotations.get(key[:-2]))
        if b is None:
            continue
        sig = lambda x: sorted((re.sub(r"\s+", " ", c.get("text") or ""), c.get("category"))
                               for c in (x.get("citations") or [])
                               if c.get("category") in CATEGORIES)
        n += 1
        same += sig(a) == sig(b)
        ha, hb = bool(sig(a)), bool(sig(b))
        both += ha and hb
        neither += not ha and not hb
        only_a += ha and not hb
        only_b += hb and not ha
    total = both + neither + only_a + only_b
    if not total:
        return None
    po = (both + neither) / total
    pa, pb = (both + only_a) / total, (both + only_b) / total
    pe = pa * pb + (1 - pa) * (1 - pb)
    return {"items": n, "identical": same / n, "kappa": (po - pe) / (1 - pe) if pe < 1 else 1.0}


def sweep(items, annotations, tool_units):
    """Of the citations an annotator found reading whole passages, how many each tool
    found — and how many neither did, which the pooled gold cannot see."""
    out = {"gold": 0}
    found = Counter()
    for key, it in items.items():
        if it["pool"] != "sweep" or key not in annotations:
            continue
        raw = it["context"]
        for c in annotations[key].get("citations") or []:
            if c.get("category") not in CATEGORIES:
                continue
            loc = locate(raw, c.get("text"), None)
            if loc is None:
                continue
            s, e = it["context_offset"] + loc[0], it["context_offset"] + loc[1]
            out["gold"] += 1
            hits = {name for name, units in tool_units.items()
                    if any(core(u)[0] < e and core(u)[1] > s for u in units.get(it["doc"], []))}
            for name in hits:
                found[name] += 1
            if not hits:
                found["neither"] += 1
            if len(hits) == len(tool_units):
                found["both"] += 1
    # In a fixed order: `hits` is a set, so the Counter's own order changes with the
    # interpreter's string hashing, and the results file must reproduce byte for byte.
    for name in ["neither", *tool_units, "both"]:
        out[name] = found[name]
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("corpus", type=Path)
    ap.add_argument("gold", type=Path)
    ap.add_argument("recite", type=Path)
    ap.add_argument("eyecite", type=Path)
    ap.add_argument("--aligned", type=Path, required=True,
                    help="the alignment the gold items were made from (baseline run)")
    ap.add_argument("--split", default="test", choices=["dev", "test", "all"])
    ap.add_argument("--json", type=Path)
    a = ap.parse_args()

    manifest = {d["id"]: d for d in map(json.loads, open(a.corpus / "manifest.jsonl"))}
    docs = [k for k in manifest if a.split == "all" or split_of(k) == a.split]
    items, annotations = load_gold(a.gold)
    gold, covered, excluded, unplaced = gold_records(items, annotations)
    # Disputes make_items.py left unannotated for the contact details in their excerpts:
    # like a header, neither tool is credited or charged there.
    withheld = a.gold / "items" / "withheld.json"
    if withheld.exists():
        for doc, s, e in json.loads(withheld.read_text()):
            excluded[doc].append((s, e))
            covered[doc].append((s, e))
    # Web addresses that only one tool reports were adjudicated by sample. Those outside
    # the sample are left out of the scoring altogether, like a header: neither credited
    # nor charged, so a tool is measured on the sample alone. A sampled address is known
    # by where it is, not by its item's number, which counts the aligned pairs before it
    # and so moves whenever either tool's output does.
    url_sampled = {(it["doc"], it["start"]) for it in items.values() if it["pool"] == "url"}
    for d in json.load(open(a.aligned)):
        for x, y in d["pairs"]:
            u = x or y
            if u and u["kind"] == "url" and not (x and y) and (d["id"], u["start"]) not in url_sampled:
                excluded[d["id"]].append((u["start"], u["end"]))
    n_auto = auto_gold(json.load(open(a.aligned)), gold, covered)

    by_path = {str((a.corpus / d["path"]).resolve()): d["id"] for d in manifest.values()}
    texts = {k: (a.corpus / d["path"]).read_text(encoding="utf-8") for k, d in manifest.items()}
    recite_units, eyecite_units = {}, {}
    for f in json.load(open(a.recite))["files"]:
        k = by_path[str(Path(f["path"]).resolve())]
        recite_units[k] = align.recite_units(f["citations"], texts[k])
    for line in open(a.eyecite):
        d = json.loads(line)
        eyecite_units[d["id"]] = align.eyecite_units(d["citations"], texts[d["id"]])

    result = {"split": a.split, "documents": len(docs), "gold_auto": n_auto,
              "gold_unplaced": unplaced, "annotated_items": sum(1 for k in annotations if k and "~" not in k), "tools": {}}
    for name, units in (("recite", recite_units), ("eyecite", eyecite_units)):
        per, fields = evaluate(units, gold, excluded, docs)
        result["tools"][name] = {
            "categories": {k: dict(v) for k, v in per.items()},
            "fields": {k: fields.rate(k) for k in sorted({k for k, _ in fields.c})},
        }

    # The same detection counts, genre by genre: the gold documents are stratified by genre
    # so that each one's numbers mean something on their own.
    genres = sorted({manifest[d].get("genre", "") for d in docs})
    result["by_genre"] = {}
    for g in genres:
        in_g = [d for d in docs if manifest[d].get("genre", "") == g]
        result["by_genre"][g] = {"documents": len(in_g)}
        for name, units in (("recite", recite_units), ("eyecite", eyecite_units)):
            per, _ = evaluate(units, gold, excluded, in_g)
            result["by_genre"][g][name] = {k: dict(v) for k, v in per.items()}

    docset = set(docs)
    for name, units in (("recite", recite_units), ("eyecite", eyecite_units)):
        r = resolution(a.gold, units, docset)
        result["tools"][name]["resolution"] = {k: r.rate(k) for k in sorted({k for k, _ in r.c})}
    result["agreement"] = agreement(items, annotations)
    result["sweep"] = sweep(items, annotations, {"recite": recite_units, "eyecite": eyecite_units})

    print(f"split={a.split} documents={len(docs)} annotated={result['annotated_items']} "
          f"auto-gold={n_auto} unplaced={unplaced}")
    header = f"{'':12}" + "".join(f"{t:>34}" for t in result["tools"])
    print(header)
    print(f"{'':12}" + "".join(f"{'P':>8}{'R':>8}{'F1':>8}{'typedF1':>10}" for _ in result["tools"]))
    for cat in ["all"] + CATEGORIES:
        row = f"{cat:12}"
        for name in result["tools"]:
            c = Counter(result["tools"][name]["categories"].get(cat, {}))
            p, r, f, pt, rt, ft = prf(c)
            fmt = lambda x: f"{x:8.3f}" if x is not None else f"{'-':>8}"
            row += fmt(p) + fmt(r) + fmt(f) + (f"{ft:10.3f}" if ft is not None else f"{'-':>10}")
        gold_n = result["tools"]["recite"]["categories"].get(cat, {}).get("gold", 0)
        print(row + f"   gold={gold_n}")
    print()
    for g, by in result["by_genre"].items():
        row = f"{g or '-':12}"
        for name in result["tools"]:
            p, r, f, pt, rt, ft = prf(Counter(by[name].get("all", {})))
            fmt = lambda x: f"{x:8.3f}" if x is not None else f"{'-':>8}"
            row += fmt(p) + fmt(r) + fmt(f) + (f"{ft:10.3f}" if ft is not None else f"{'-':>10}")
        print(row + f"   gold={by['recite'].get('all', {}).get('gold', 0)} documents={by['documents']}")
    print()
    keys = sorted(set(result["tools"]["recite"]["fields"]) | set(result["tools"]["eyecite"]["fields"]))
    for k in keys:
        row = f"{k:18}"
        for name in result["tools"]:
            r, n = result["tools"][name]["fields"].get(k, (None, 0))
            row += f"{(r if r is not None else float('nan')):>10.3f} (n={n:<5})"
        print(row)
    print()
    for k in sorted(result["tools"]["recite"]["resolution"]):
        row = f"{k:18}"
        for name in result["tools"]:
            r, n = result["tools"][name]["resolution"].get(k, (None, 0))
            row += f"{(r if r is not None else float('nan')):>10.3f} (n={n:<5})"
        print(row)
    print("agreement", result["agreement"])
    print("sweep (all splits)", result["sweep"])
    if a.json:
        json.dump(result, open(a.json, "w"), indent=1)


if __name__ == "__main__":
    main()
