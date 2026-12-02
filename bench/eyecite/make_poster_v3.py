#!/usr/bin/env python3
"""The third benchmark poster: recite against eyecite on five gigabytes of public-domain law.

    make_poster_v3.py GOLD_DIR OUT.html

GOLD_DIR is gold-v3/. Everything on the page is computed from what it holds:
`results/score-{test,all}.json` (score.py), `results/merge.json` (merge_passes.py),
`results/whole.json` (run_all.py's summary of the whole corpus), `documents.jsonl` (the
gold documents and their strata) and `items/` (what was annotated). Only the prose around
the numbers is written by hand.
"""

import html
import json
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import goldfiles  # noqa: E402

CATS = [("all", "All citations"), ("case", "Cases"), ("statute", "Statutes & regulations"),
        ("secondary", "Books & journals"), ("id", "Id."), ("supra", "Supra"), ("url", "Web addresses")]
TOOLS = [("recite", "recite"), ("eyecite", "eyecite 2.7.8")]
GENRES = [("opinion", "Court opinions"), ("brief", "Briefs of the United States"),
          ("report", "CRS reports"), ("memo", "OLC opinions"), ("rule", "Federal Register rules")]
# The same, as they read inside a sentence.
IN_TEXT = {"opinion": "court opinions", "brief": "briefs of the United States", "report": "CRS reports",
           "memo": "OLC opinions", "rule": "Federal Register rules"}


def prf(c):
    c = Counter(c or {})
    p = c["pred_ok"] / c["pred"] if c["pred"] else None
    r = c["found"] / c["gold"] if c["gold"] else None
    f = 2 * p * r / (p + r) if p and r else None
    return {"p": p, "r": r, "f1": f, "gold": c["gold"]}


def f3(x):
    return "–" if x is None else f"{x:.3f}"


def cats_of(score):
    return {t: {k: prf(score["tools"][t]["categories"].get(k)) for k, _ in CATS} for t, _ in TOOLS}


def dot_plot(cats):
    """F1 by category, one row per category, a dot per tool on a shared axis."""
    rows = [k for k, _ in CATS if cats["recite"][k]["f1"] is not None]
    # The values that matter sit between 0.8 and 1; one far below would flatten the rest
    # against the right edge, so it is pinned to the left edge and labelled.
    lo = 0.75
    w, left, right, rh, top = 720, 190, 24, 34, 28
    h = top + rh * len(rows) + 30
    x = lambda v: left + (v - lo) / (1 - lo) * (w - left - right)  # noqa: E731
    out = [f'<svg viewBox="0 0 {w} {h}" role="img" aria-label="F1 by kind of citation for each tool" class="dots">']
    for i in range(6):
        tv = lo + i * (1 - lo) / 5
        out.append(f'<line x1="{x(tv):.1f}" x2="{x(tv):.1f}" y1="{top - 8}" y2="{h - 26}" class="grid"/>')
        out.append(f'<text x="{x(tv):.1f}" y="{h - 10}" class="tick" text-anchor="middle">{tv:.2f}</text>')
    label = dict(CATS)
    for i, k in enumerate(rows):
        y = top + rh * i + rh / 2
        out.append(f'<text x="{left - 12}" y="{y + 4:.1f}" class="row" text-anchor="end">{html.escape(label[k])}</text>')
        vals = [max(lo, cats[t][k]["f1"]) for t, _ in TOOLS if cats[t][k]["f1"] is not None]
        out.append(f'<line x1="{x(min(vals)):.1f}" x2="{x(max(vals)):.1f}" y1="{y:.1f}" y2="{y:.1f}" class="span"/>')
        for n, (t, name) in enumerate(TOOLS):
            c = cats[t][k]
            v = c["f1"]
            if v is None:
                continue
            tip = html.escape(f"{name} · {label[k]}: F1 {v:.3f} (P {f3(c['p'])}, R {f3(c['r'])})")
            if v < lo:
                cx = x(lo)
                out.append(f'<g class="pt" data-tip="{tip}"><circle cx="{cx:.1f}" cy="{y:.1f}" r="12" class="hit"/>'
                           f'<path d="M{cx - 7:.1f} {y:.1f} L{cx + 3:.1f} {y - 6:.1f} L{cx + 3:.1f} {y + 6:.1f} Z" class="s{n + 1}"/>'
                           f'<text x="{cx + 9:.1f}" y="{y + 4:.1f}" class="tick">{v:.3f}</text></g>')
                continue
            out.append(f'<g class="pt" data-tip="{tip}"><circle cx="{x(v):.1f}" cy="{y:.1f}" r="12" class="hit"/>'
                       f'<circle cx="{x(v):.1f}" cy="{y:.1f}" r="5.5" class="s{n + 1}"/></g>')
    out.append("</svg>")
    return "\n".join(out)


def score_rows(rows):
    """Rows of (label, gold, {tool: prf}) as a table of P, R and F1, the better one marked."""
    head = "".join(f'<th colspan="3" class="tool s{n + 1}t">{html.escape(name)}</th>' for n, (_, name) in enumerate(TOOLS))
    sub = "".join("<th>P</th><th>R</th><th>F1</th>" for _ in TOOLS)
    body = []
    for name, note, by in rows:
        cells = []
        for t, _ in TOOLS:
            for m in ("p", "r", "f1"):
                v = by[t][m]
                best = max((by[u][m] or 0) for u, _ in TOOLS)
                cls = ' class="best"' if v is not None and round(v, 3) == round(best, 3) else ""
                cells.append(f"<td{cls}>{f3(v)}</td>")
        body.append(f'<tr><th scope="row">{html.escape(name)}<small>{html.escape(note)}</small></th>{"".join(cells)}</tr>')
    return (f'<table class="scores"><thead><tr><th></th>{head}</tr><tr><th></th>{sub}</tr></thead>'
            f"<tbody>{''.join(body)}</tbody></table>")


def table(cats):
    return score_rows([(name, f"{cats['recite'][k]['gold']:,} gold", {t: cats[t][k] for t, _ in TOOLS})
                       for k, name in CATS])


def genre_table(score):
    rows = []
    for g, name in GENRES:
        by = score["by_genre"].get(g)
        if not by:
            continue
        p = {t: prf(by[t].get("all")) for t, _ in TOOLS}
        rows.append((name, f"{by['documents']:,} documents · {p['recite']['gold']:,} gold", p))
    return score_rows(rows)


def parts_table(score):
    t = score["tools"]
    rows = []
    for group in ("fields", "resolution"):
        for k in sorted(set(t["recite"][group]) | set(t["eyecite"][group])):
            cells = []
            for tool, _ in TOOLS:
                r, n = t[tool][group].get(k, (None, 0))
                cells.append(f"<td>{f3(r)}<small>n={n:,}</small></td>")
            rows.append(f'<tr><th scope="row">{html.escape(k)}</th>{"".join(cells)}</tr>')
    head = "".join(f'<th class="s{n + 1}t">{html.escape(name)}</th>' for n, (_, name) in enumerate(TOOLS))
    return f'<table class="parts"><thead><tr><th></th>{head}</tr></thead><tbody>{"".join(rows)}</tbody></table>'


def whole_table(whole):
    rows = []
    tot = Counter()
    for g, name in GENRES:
        b = whole["by_genre"].get(g)
        if not b:
            continue
        r = sum(v for k, v in b.items() if k.startswith("recite:"))
        e = sum(v for k, v in b.items() if k.startswith("eyecite:"))
        a = sum(v for k, v in b.items() if k.startswith("agree:"))
        tot.update({"d": b["documents"], "b": b["bytes"], "r": r, "e": e, "a": a})
        rows.append((name, b["documents"], b["bytes"], r, e, a))
    rows.append(("All", tot["d"], tot["b"], tot["r"], tot["e"], tot["a"]))
    body = "".join(
        f'<tr{" class=total" if name == "All" else ""}><th scope="row">{html.escape(name)}</th><td>{d:,}</td>'
        f"<td>{b / 1e6:,.0f} MB</td><td>{r:,}</td><td>{e:,}</td><td>{a:,}</td></tr>"
        for name, d, b, r, e, a in rows)
    return ('<table><thead><tr><th></th><th>documents</th><th>text</th><th class="s1t">recite found</th>'
            '<th class="s2t">eyecite found</th><th>both, the same citation</th></tr></thead>'
            f"<tbody>{body}</tbody></table>")


def main():
    gold, out = Path(sys.argv[1]), Path(sys.argv[2])
    res = gold / "results"
    test = json.load(open(res / "score-test.json"))
    allr = json.load(open(res / "score-all.json"))
    merge = json.load(open(res / "merge.json"))
    whole = json.load(open(res / "whole.json"))
    docs = list(goldfiles.records(gold / "documents.jsonl"))
    pools = Counter()
    for f in goldfiles.jsonl_files(gold / "items"):
        pools[f.name[: -len(goldfiles.SUFFIX)]] += sum(1 for _ in goldfiles.records(f))
    strata = len({d["stratum"] for d in docs})
    C, CA = cats_of(test), cats_of(allr)
    R, E = C["recite"], C["eyecite"]

    lead = (f"On the {test['documents']:,}-document test split, recite finds and reads citations with F1 "
            f"{f3(R['all']['f1'])}, against eyecite's {f3(E['all']['f1'])}. Its precision is "
            f"{f3(R['all']['p'])} and its recall {f3(R['all']['r'])}; eyecite's are {f3(E['all']['p'])} "
            f"and {f3(E['all']['r'])}.")

    res_r, res_e = (test["tools"][t]["resolution"].get("resolve all", (None, 0))[0] for t in ("recite", "eyecite"))
    speedup = whole["recite_mb_s"] / whole["eyecite_mb_s"]
    tiles = [
        ("Statutes & regulations, F1", f3(R["statute"]["f1"]), f"eyecite {f3(E['statute']['f1'])}"),
        ("Short forms tied to their authority", f3(res_r), f"eyecite {f3(res_e)}"),
        ("Throughput, one core", f"{speedup:.0f}×",
         f"recite {whole['recite_mb_s']:.1f} MB/s · eyecite {whole['eyecite_mb_s']:.2f} MB/s"),
    ]
    tiles_html = "".join(f'<div class="tile"><div class="k">{html.escape(k)}</div><div class="v">{html.escape(v)}</div>'
                         f'<div class="d">{html.escape(d)}</div></div>' for k, v, d in tiles)

    # Where eyecite is ahead, say so, measure by measure.
    ahead = []
    for k, name in CATS:
        for m, word in (("f1", "F1"), ("p", "precision"), ("r", "recall")):
            if E[k][m] is not None and R[k][m] is not None and round(E[k][m], 3) > round(R[k][m], 3):
                ahead.append(f"{name.lower()} {word} ({f3(E[k][m])} to {f3(R[k][m])})")
    ahead_note = ("Eyecite is ahead on " + "; ".join(ahead) + ".") if ahead else "Eyecite is ahead on no measure."

    m = merge["citations"]
    ms = merge["short_forms"]
    agr = test["agreement"]
    sw = test["sweep"]
    genres = Counter(d["stratum"].split("/")[0] for d in docs)
    page = TEMPLATE
    for key, val in {
        "LEAD": html.escape(lead),
        "TILES": tiles_html,
        "AHEAD": html.escape(ahead_note),
        "DOTS": dot_plot(C),
        "TABLE": table(C),
        "TABLE_ALL": table(CA),
        "GENRE": genre_table(test),
        "PARTS": parts_table(test),
        "WHOLE": whole_table(whole),
        "CORPUS_DOCS": f"{whole['documents']:,}",
        "CORPUS_GB": f"{whole['bytes'] / 1e9:.2f}",
        "RECITE_S": f"{whole['recite_s_one_thread']:,.0f}",
        "EYECITE_S": f"{whole['eyecite_s_one_core']:,.0f}",
        "RECITE_FAIL": f"{whole['recite_failures']:,}",
        "EYECITE_FAIL": f"{whole['eyecite_errors']:,}",
        "MACHINE": html.escape(f" Measured on {whole['machine']}." if whole.get("machine") else ""),
        "GOLD_DOCS": f"{len(docs):,}",
        "STRATA": f"{strata}",
        "GOLD_GENRES": html.escape(", ".join(f"{genres[g]:,} {IN_TEXT[g]}" for g, _ in GENRES if genres[g])),
        "TEST_DOCS": f"{test['documents']:,}",
        "ALL_DOCS": f"{allr['documents']:,}",
        "GOLD_TEST": f"{R['all']['gold']:,}",
        "GOLD_ALL": f"{CA['recite']['all']['gold']:,}",
        "ITEMS": f"{m['items']:,}",
        "POOLS": html.escape(f"every place the tools disagreed ({pools['dispute']:,}), a sample of where they agreed "
                             f"({pools['agree']:,}) and of the parts they read ({pools['fields']:,}), web addresses one "
                             f"tool alone found ({pools['url']:,}), and {pools['sweep']:,} passages read whole"),
        "AUTO": f"{allr['gold_auto']:,}",
        "AGREE": f"{m['agree']:,}",
        "AGREE_PCT": f"{m['agree'] / m['items'] * 100:.1f}",
        "C_A": f"{m['c sides with a']:,}",
        "C_B": f"{m['c sides with b']:,}",
        "THREE": f"{m['three-way']:,}",
        "DISPUTED": f"{m['items'] - m['agree']:,}",
        "KAPPA": f"{agr['kappa']:.3f}",
        "IDENTICAL": f"{agr['identical'] * 100:.1f}",
        "S_ITEMS": f"{ms['items']:,}",
        "S_AGREE": f"{ms['agree']:,}",
        "S_C": f"{ms['c decides']:,}",
        "S_THREE": f"{ms['three-way']:,}",
        "SW_GOLD": f"{sw['gold']:,}",
        "SW_NEITHER": f"{sw['neither']:,}",
        "SW_R": f"{sw['recite']:,}",
        "SW_E": f"{sw['eyecite']:,}",
        "UNPLACED": f"{test['gold_unplaced']}",
    }.items():
        page = page.replace("{{" + key + "}}", val)
    if "{{" in page:
        raise SystemExit(f"unfilled: {page[page.index('{{'):page.index('{{') + 40]}")
    out.write_text(page)
    print(f"wrote {out}")


TEMPLATE = """<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>recite v. eyecite, v3</title>
<style>
:root{color-scheme:light;--surface:#fcfcfb;--card:#ffffff;--line:#e4e3df;--text:#0b0b0b;--text2:#52514e;--muted:#8a8984;
--s1:#2a78d6;--s2:#eb6834;--good:#e9f2fc}
@media (prefers-color-scheme:dark){:root:not([data-theme="light"]){color-scheme:dark;--surface:#1a1a19;--card:#222220;--line:#3a3936;
--text:#f0efec;--text2:#c3c2b7;--muted:#8f8e86;--s1:#3987e5;--s2:#d95926;--good:#1f2c3b}}
:root[data-theme="dark"]{color-scheme:dark;--surface:#1a1a19;--card:#222220;--line:#3a3936;--text:#f0efec;--text2:#c3c2b7;
--muted:#8f8e86;--s1:#3987e5;--s2:#d95926;--good:#1f2c3b}
*{box-sizing:border-box}body{margin:0;background:var(--surface);color:var(--text);font:15px/1.5 -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,sans-serif}
main{max-width:1040px;margin:0 auto;padding:32px 16px 48px}
h1{font-size:30px;line-height:1.15;margin:0 0 6px;letter-spacing:-.01em}h2{font-size:17px;margin:34px 0 10px}
.sub{color:var(--text2);margin:0 0 18px;max-width:860px}.lead{font-size:18px;max-width:820px}
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(220px,1fr));gap:12px;margin:18px 0 6px}
.tile{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:14px 16px}
.tile .k{color:var(--text2);font-size:13px}.tile .v{font-size:34px;font-weight:650;font-variant-numeric:tabular-nums}.tile .d{color:var(--text2);font-size:13px}
.note{color:var(--text2);font-size:13px;max-width:820px}
.card{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:14px 16px;overflow-x:auto}
.legend{display:flex;gap:18px;flex-wrap:wrap;font-size:13px;color:var(--text2);margin:0 0 6px}
.legend i{display:inline-block;width:10px;height:10px;border-radius:50%;margin-right:6px;vertical-align:-1px}
svg.dots{width:100%;height:auto;display:block}.grid{stroke:var(--line);stroke-width:1}.span{stroke:var(--muted);stroke-width:2;opacity:.45}
.tick{fill:var(--muted);font-size:12px}.row{fill:var(--text);font-size:13px}.hit{fill:transparent}
.s1{fill:var(--s1)}.s2{fill:var(--s2)}.pt circle:not(.hit){stroke:var(--card);stroke-width:2}
.pt:hover circle:not(.hit){r:7}.pt text{paint-order:stroke;stroke:var(--card);stroke-width:5px;stroke-linejoin:round}
table{border-collapse:collapse;font-variant-numeric:tabular-nums;font-size:13.5px;width:100%}
th,td{padding:5px 8px;text-align:right;border-bottom:1px solid var(--line)}td{white-space:nowrap}th[scope=row]{text-align:left;font-weight:500}
th small,td small{display:block;color:var(--muted);font-size:11px;font-weight:400}
thead th{color:var(--text2);font-weight:600}td.best{background:var(--good);font-weight:600}tr.total th,tr.total td{font-weight:650}
.s1t{border-bottom:2px solid var(--s1)}.s2t{border-bottom:2px solid var(--s2)}
.cols{display:grid;grid-template-columns:1fr 1fr;gap:16px}@media (max-width:760px){.cols{grid-template-columns:1fr}}
#tip{position:fixed;pointer-events:none;background:var(--text);color:var(--surface);font-size:12.5px;padding:6px 9px;border-radius:6px;opacity:0;transition:opacity .08s;max-width:320px}
footer{color:var(--muted);font-size:12.5px;margin-top:36px}
details summary{cursor:pointer;color:var(--text2);font-size:13.5px;margin:10px 0}
</style></head><body><main>
<h1>recite against eyecite: five gigabytes of public-domain law</h1>
<p class="sub">{{CORPUS_DOCS}} documents and {{CORPUS_GB}} GB of text, all of it judicial opinions or works of the United States government. Accuracy is measured on {{GOLD_DOCS}} of them, drawn in {{STRATA}} strata of genre, court and era; every number below is from the {{TEST_DOCS}}-document test split, unless it says otherwise.</p>
<p class="lead">{{LEAD}}</p>
<div class="tiles">{{TILES}}</div>
<p class="note">{{AHEAD}}</p>
<h2>F1 by kind of citation</h2>
<div class="legend"><span><i style="background:var(--s1)"></i>recite</span><span><i style="background:var(--s2)"></i>eyecite 2.7.8</span></div>
<div class="card">{{DOTS}}</div>
<p class="note">The axis starts at 0.75 so that differences of a few thousandths are visible; a value below it is pinned to the left edge with its value beside it. Read the exact values from the table.</p>
<h2>Precision, recall and F1, held out</h2>
<div class="card">{{TABLE}}</div>
<p class="note">Highlighted: the better of the two (ties both). Detection is scored by one-to-one overlap of each tool's citation with the gold one; a citation counts as found whatever the tool called it, and as precise only if it is a citation at all. {{GOLD_TEST}} gold citations in the test split.</p>
<details><summary>The same table over all {{ALL_DOCS}} gold documents ({{GOLD_ALL}} gold citations)</summary><div class="card">{{TABLE_ALL}}</div></details>
<h2>By genre</h2>
<div class="card">{{GENRE}}</div>
<p class="note">Every citation in each genre's test documents. The genres other than opinions are small strata of their own: the numbers are each measured on a few hundred to a few thousand citations.</p>
<h2>Reading the parts, and tying short forms to their authority</h2>
<div class="card">{{PARTS}}</div>
<p class="note">A part is scored only on citations both the tool and the gold found; fields are counted on adjudicated gold alone, never on agreements whose fields were copied from a tool. "resolve" is whether an Id., a short form or a supra is tied to the right earlier citation.</p>
<h2>The whole corpus</h2>
<div class="card">{{WHOLE}}</div>
<div class="cols">
<div><p class="note">Both tools over every document. recite failed on {{RECITE_FAIL}} (no panic, no timeout) and eyecite raised on {{EYECITE_FAIL}}. "Both" counts citations the two read as the same authority: the same reporter as each resolved it, volume and page, or the same title, code and section.</p></div>
<div><p class="note">recite took {{RECITE_S}} seconds on one thread for all of it; eyecite {{EYECITE_S}} core-seconds.{{MACHINE}} recite's time includes starting, reading every file and writing its JSON; eyecite's is the time inside the library, handed text in memory. Indicative, not a controlled comparison.</p></div>
</div>
<h2>How the gold standard was made</h2>
<p class="note">{{GOLD_DOCS}} documents: {{GOLD_GENRES}}. {{ITEMS}} regions were adjudicated: {{POOLS}}. The annotators were Claude agents, each given the guidelines, the text and a marked region, never either tool's output. Every region was read twice, blind. The two readings named the same citations, of the same kinds, in {{IDENTICAL}}% of regions, and agreed on whether a region held a citation at all with κ = {{KAPPA}}; counting volume, reporter, page, title and section too, they agreed on {{AGREE}} ({{AGREE_PCT}}%). The {{DISPUTED}} they did not agree on went to a third, blind reader: it sided with the first reading on {{C_A}}, with the second on {{C_B}}, and on {{THREE}} gave a third answer, which stands. {{S_ITEMS}} short forms were read the same way: {{S_AGREE}} agreed, the third reader settled {{S_C}}, and {{S_THREE}} were three-way. A further {{AUTO}} places where both tools found the same citation were taken as read. {{UNPLACED}} annotated citations, across both splits, could not be placed in the text: a stray control character sits inside each, which the readers left out. They are left out of the gold, and neither tool is credited for finding them.</p>
<p class="note">The sweep: in passages read whole, annotators found {{SW_GOLD}} citations; recite found {{SW_R}} of them, eyecite {{SW_E}}, and neither {{SW_NEITHER}}, which a gold standard pooled from the two tools would never see. Documents are split 60/40 by a hash of their id, and nothing was tuned on the test split.</p>
<footer>Built by bench/eyecite/make_poster_v3.py from gold-v3/results.</footer>
</main><div id="tip" role="tooltip"></div>
<script>
const tip=document.getElementById('tip');
document.querySelectorAll('.pt').forEach(g=>{
 g.addEventListener('mousemove',e=>{tip.textContent=g.dataset.tip;tip.style.opacity=1;
  tip.style.left=Math.min(e.clientX+14,innerWidth-330)+'px';tip.style.top=(e.clientY+14)+'px'});
 g.addEventListener('mouseleave',()=>{tip.style.opacity=0});
});
</script></body></html>
"""

if __name__ == "__main__":
    main()
