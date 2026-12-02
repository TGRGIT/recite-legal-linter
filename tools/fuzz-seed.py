#!/usr/bin/env python3
"""Write the starting corpus for every fuzz target in fuzz/.

A fuzzer that starts from nothing spends its first hours discovering that a citation has
a volume, a reporter and a page. This starts it from the citations the project already
has: the 1,200-odd texts in crates/recite-core/tests/data that the corpus, guide, Indigo
Book and McGill drivers check, each one a sentence somebody wrote down because recite once
got it wrong or had to keep getting it right. Around them it builds what the other targets
read -- .docx archives, PDFs, CourtListener's, Drive's and Graph's answers, links, URLs,
configurations -- by hand, in the shapes those services actually send.

Every file written is named `seed-*`. The seeds are rewritten on every run and libFuzzer's
own discoveries (named by their SHA-1) are left alone, so this is safe to run before every
fuzzing session, and `make fuzz` does.

    tools/fuzz-seed.py [--out fuzz/corpus] [TARGET...]

With target names, only those corpora are written.
"""

import argparse
import io
import json
import pathlib
import re
import sys
import tomllib
import zipfile
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
DATA = ROOT / "crates/recite-core/tests/data"

# fuzz/src/lib.rs's SEPARATOR: between a protocol target's header and its answers.
SEP = "\n=====\n"


# ---------------------------------------------------------------------------
# The texts
# ---------------------------------------------------------------------------


# The test corpora the seeds are drawn from. One that is absent is skipped.
CORPORA = [
    "corpus.toml",
    "rule_examples.toml",
    "indigo.toml",
    "mcgill.toml",
]


def texts():
    """Every text in the test corpora, with whether it is a McGill one."""
    out = []
    for name in CORPORA:
        if not (DATA / name).is_file():
            continue
        doc = tomllib.loads((DATA / name).read_text(encoding="utf-8"))
        for table in ("check", "example"):
            for entry in doc.get(table, []):
                text = entry.get("text")
                if text:
                    out.append((text, name == "mcgill.toml"))
    return out


# A case name, read leftwards from the comma before its volume: good enough to italicise
# most of the corpus's, which is all a seed needs.
CASE_NAME = re.compile(
    r"(?<![\w*])((?:In re |Ex parte )?[A-Z][\w.'’&-]*(?: [\w.'’&,-]+)*? v\.? [\w.'’&-]+(?: [\w.'’&-]+)*?)(?=, \d)"
)

MULTIBYTE = [
    "See 42 U.S.C. §1983 (1994) for the rule.",
    "See Smith v. Jones Company et al., 12 F.3d 1, 4-19 (2d. Cir. 1990) — and § 2 besides.",
    "In O’Brien v. Ünited States Steel Company, 123 F.3rd 456 (2d Cir. 1920), the ‘orbit’ widened.",
    "Citing Müller v. Böhm Company et al., 248 N.Y. 339, 341 (1928); see also §1983.",
    "The ¶ 12 holding of Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005) — “settled” — governs. 𝔉 v. 𝔊, 1 U.S. 1 (1790).",
]


def markdown_of(text):
    return CASE_NAME.sub(r"*\1*", text)


def utf16_len(s):
    return len(s.encode("utf-16-le")) // 2


# ---------------------------------------------------------------------------
# .docx
# ---------------------------------------------------------------------------

W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'


def esc(s):
    return s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def r(text, props=""):
    rpr = f"<w:rPr>{props}</w:rPr>" if props else ""
    return f'<w:r>{rpr}<w:t xml:space="preserve">{esc(text)}</w:t></w:r>'


def para_of(text, footnote=None):
    """A paragraph with its case names in italics, and perhaps a footnote reference."""
    runs, at = [], 0
    for m in CASE_NAME.finditer(text):
        runs.append(r(text[at : m.start()]))
        runs.append(r(m.group(1), "<w:i/>"))
        at = m.end()
    runs.append(r(text[at:]))
    if footnote is not None:
        runs.append(f'<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="{footnote}"/></w:r>')
    return "<w:p>" + "".join(runs) + "</w:p>"


def part(root, body):
    return f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><{root} {W}>{body}</{root}>'


def document_xml(body):
    return part("w:document", f"<w:body>{body}</w:body>")


def footnotes_xml(notes):
    body = '<w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote>'
    body += '<w:footnote w:type="continuationSeparator" w:id="0"><w:p/></w:footnote>'
    for fid, text in notes:
        body += f'<w:footnote w:id="{fid}">{para_of(text)}</w:footnote>'
    return part("w:footnotes", body)


STYLES = part(
    "w:styles",
    '<w:style w:type="character" w:styleId="Emphasis"><w:rPr><w:i/></w:rPr></w:style>'
    '<w:style w:type="character" w:styleId="CaseName"><w:basedOn w:val="Emphasis"/></w:style>'
    '<w:style w:type="character" w:styleId="Plain"><w:basedOn w:val="CaseName"/><w:rPr><w:i w:val="0"/></w:rPr></w:style>'
    '<w:style w:type="character" w:styleId="Hidden"><w:rPr><w:vanish/></w:rPr></w:style>'
    '<w:style w:type="paragraph" w:styleId="BlockQuote"><w:rPr><w:sz w:val="20"/></w:rPr></w:style>'
    '<w:style w:type="character" w:styleId="FootnoteReference"><w:rPr><w:vertAlign w:val="superscript"/></w:rPr></w:style>',
)


def docx(parts, deflate=True):
    """An archive of `parts` ({name: str or bytes}), with the two files Word insists on."""
    buf = io.BytesIO()
    method = zipfile.ZIP_DEFLATED if deflate else zipfile.ZIP_STORED
    with zipfile.ZipFile(buf, "w", method) as z:
        z.writestr(
            "[Content_Types].xml",
            '<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="xml" ContentType="application/xml"/></Types>',
        )
        z.writestr("_rels/.rels", '<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"/>')
        for name, content in parts.items():
            z.writestr(name, content)
    return buf.getvalue()


# Each of these exercises one thing the reader has to understand; together they are what
# a brief written in Word actually contains.
FEATURES = {
    "tracked": (
        '<w:p><w:r><w:t xml:space="preserve">See </w:t></w:r>'
        '<w:ins w:id="1" w:author="A"><w:r><w:rPr><w:i/></w:rPr><w:t>Roe v. Wade</w:t></w:r></w:ins>'
        '<w:del w:id="2" w:author="A"><w:r><w:rPr><w:i/></w:rPr><w:delText>Doe v. Bolton</w:delText></w:r></w:del>'
        '<w:r><w:t xml:space="preserve">, 410 U.S. 113, 164 (1973).</w:t></w:r>'
        '<w:moveFrom w:id="3" w:author="A"><w:r><w:t> Moved.</w:t></w:r></w:moveFrom></w:p>'
    ),
    "table": (
        '<w:tbl><w:tr><w:tc><w:p>' + r("Brown v. Bd. of Educ.", "<w:i/>") + r(", 347 U.S. 483 (1954)") + "</w:p></w:tc>"
        '<w:tc><w:p>' + r("42 U.S.C. § 1983 (2018)") + "</w:p></w:tc></w:tr>"
        '<w:tr><w:tc><w:tbl><w:tr><w:tc><w:p>' + r("Id. at 495.") + "</w:p></w:tc></w:tr></w:tbl></w:tc></w:tr></w:tbl>"
    ),
    "fields": (
        '<w:p><w:fldSimple w:instr=" TA \\l &quot;Roe v. Wade&quot; \\s &quot;Roe&quot; \\c 1 ">'
        + r("Roe, 410 U.S. at 160.")
        + "</w:fldSimple>"
        '<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> HYPERLINK "https://www.courtlistener.com/" </w:instrText></w:r>'
        '<w:r><w:fldChar w:fldCharType="separate"/></w:r>' + r(" Miranda v. Arizona, 384 U.S. 436 (1966)") + '<w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>'
    ),
    "styles": (
        '<w:p><w:pPr><w:pStyle w:val="BlockQuote"/></w:pPr>'
        + r("Chevron U.S.A. Inc. v. NRDC", '<w:rStyle w:val="CaseName"/>')
        + r(", 467 U.S. 837, 842-43 (1984); ")
        + r("Smith v. Jones", '<w:rStyle w:val="Plain"/>')
        + r(", 12 F.3d 1 (2d Cir. 1990)")
        + r(" (hidden)", '<w:rStyle w:val="Hidden"/>')
        + r(" Ibid.", "<w:smallCaps/><w:u w:val=\"single\"/>")
        + "</w:p>"
    ),
    "symbols": (
        '<w:p><w:r><w:t>42 U.S.C. </w:t></w:r><w:r><w:sym w:font="Times" w:char="00A7"/></w:r>'
        '<w:r><w:tab/><w:t>1983</w:t><w:br/><w:t xml:space="preserve"> (2018). </w:t><w:noBreakHyphen/><w:softHyphen/></w:r>'
        '<w:hyperlink w:anchor="x"><w:r><w:t>Palsgraf v. Long Island R.R., 248 N.Y. 339 (1928)</w:t></w:r></w:hyperlink>'
        '<w:smartTag w:element="x"><w:r><w:t xml:space="preserve"> &#x2019;&#167;&amp;</w:t></w:r></w:smartTag>'
        '<w:sdt><w:sdtContent><w:r><w:t xml:space="preserve"> Id. at 341.</w:t></w:r></w:sdtContent></w:sdt></w:p>'
    ),
}


def docx_seeds(all_texts):
    seeds = {}
    plain = [t for t, mcgill in all_texts if not mcgill]
    for i in range(0, min(len(plain), 400), 10):
        group = plain[i : i + 4]
        body = "".join(para_of(t, footnote=1 if j == 0 else None) for j, t in enumerate(group))
        seeds[f"corpus-{i:04}"] = docx(
            {
                "word/document.xml": document_xml(body),
                "word/styles.xml": STYLES,
                "word/footnotes.xml": footnotes_xml([(1, plain[(i + 5) % len(plain)])]),
            },
            deflate=i % 20 == 0,
        )
    for name, body in FEATURES.items():
        seeds[f"feature-{name}"] = docx({"word/document.xml": document_xml(body), "word/styles.xml": STYLES})
    everything = "".join(FEATURES.values()) + para_of(plain[0], footnote=1)
    seeds["feature-all-parts"] = docx(
        {
            "word/document.xml": document_xml(everything + '<w:p><w:r><w:endnoteReference w:id="1"/></w:r></w:p>'),
            "word/styles.xml": STYLES,
            "word/footnotes.xml": footnotes_xml([(1, "See Casey, 505 U.S. at 833; id. at 834.")]),
            "word/endnotes.xml": part("w:endnotes", f'<w:endnote w:id="1">{para_of("Smith, supra note 1, at 5.")}</w:endnote>'),
            "word/comments.xml": part("w:comments", f'<w:comment w:id="0" w:author="R">{para_of("Cite Miranda v. Arizona, 384 U.S. 436 (1966)?")}</w:comment>'),
            "word/header1.xml": part("w:hdr", para_of("Brief of Appellant, No. 24-1234 (9th Cir.)")),
            "word/header10.xml": part("w:hdr", para_of("Second header")),
            "word/footer1.xml": part("w:ftr", para_of("Page 2 of 9")),
        }
    )
    seeds["utf16-document"] = docx({"word/document.xml": b"\xff\xfe" + document_xml(para_of(plain[1])).encode("utf-16-le")})
    seeds["no-document"] = docx({"word/styles.xml": STYLES})
    seeds["markup-no-text"] = docx({"word/document.xml": document_xml("<w:p/>" * 40)})
    return seeds


def docx_part_seeds(all_texts):
    plain = [t for t, mcgill in all_texts if not mcgill]
    parts = [
        document_xml("".join(FEATURES.values()) + para_of(plain[2], footnote=1)),
        footnotes_xml([(1, plain[3]), (2, "Id. at 5.")]),
        part("w:endnotes", f'<w:endnote w:id="1">{para_of(plain[4])}</w:endnote>'),
        STYLES,
        part("w:comments", f'<w:comment w:id="0" w:author="R">{para_of(plain[5])}</w:comment>'),
        part("w:hdr", para_of("Brief of Appellant, No. 24-1234 (9th Cir.)")),
        part("w:ftr", para_of("Page 2 of 9")),
    ]
    seeds = {}
    for i, xml in enumerate(parts):
        for bits in (0, 8, 16):
            seeds[f"part{i}-{bits}"] = bytes([i | bits]) + xml.encode("utf-8")
    return seeds


# ---------------------------------------------------------------------------
# PDF
# ---------------------------------------------------------------------------


def pdf_string(s):
    return "(" + s.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)") + ")"


class Pdf:
    """Just enough of a PDF writer to make a well-formed file with a correct xref."""

    def __init__(self):
        self.objects = []

    def add(self, body):
        self.objects.append(body if isinstance(body, bytes) else body.encode("latin-1"))
        return len(self.objects)

    def stream(self, data, extra="", compress=False):
        if compress:
            data = zlib.compress(data)
            extra += " /Filter /FlateDecode"
        return self.add(f"<< /Length {len(data)}{extra} >>\nstream\n".encode("latin-1") + data + b"\nendstream")

    def build(self, root):
        out = bytearray(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")
        offsets = []
        for i, body in enumerate(self.objects, start=1):
            offsets.append(len(out))
            out += f"{i} 0 obj\n".encode() + body + b"\nendobj\n"
        xref = len(out)
        out += f"xref\n0 {len(self.objects) + 1}\n0000000000 65535 f \n".encode()
        for off in offsets:
            out += f"{off:010} 00000 n \n".encode()
        out += f"trailer\n<< /Size {len(self.objects) + 1} /Root {root} 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
        return bytes(out)


def text_lines(lines, font="/F1", size=12, x=72, y=720, leading=14):
    """`BT … ET` setting each line below the last. A line is a string, or a list of
    (font, text) runs for a line that changes typeface."""
    ops = [f"BT {font} {size} Tf {leading} TL {x} {y} Td"]
    for line in lines:
        runs = line if isinstance(line, list) else [(font, line)]
        for f, t in runs:
            ops.append(f"{f} {size} Tf {pdf_string(t)} Tj")
        ops.append("T*")
    ops.append("ET")
    return "\n".join(ops)


def pdf_doc(pages, compress=False, form=None, differences=False):
    """A PDF of `pages` content streams (str), with the fonts the reader distinguishes."""
    p = Pdf()
    f1 = p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman /Encoding /WinAnsiEncoding >>")
    f2 = p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Times-Italic /Encoding /WinAnsiEncoding >>")
    f3 = p.add("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique >>")
    fonts = f"/F1 {f1} 0 R /F2 {f2} 0 R /F3 {f3} 0 R"
    if differences:
        cmap = (
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n"
            "1 begincodespacerange <01> <05> endcodespacerange\n"
            "5 beginbfchar <01> <0052> <02> <006F> <03> <0065> <04> <0020> <05> <00A7> endbfchar\n"
            "endcmap CMapName currentdict /CMap defineresource pop end end"
        ).encode()
        tu = p.stream(cmap)
        f4 = p.add(
            "<< /Type /Font /Subtype /Type1 /BaseFont /ABCDEF+Garamond-Italic "
            f"/Encoding << /Type /Encoding /Differences [1 /R /o /e /space /section] >> /ToUnicode {tu} 0 R "
            "/FontDescriptor << /Type /FontDescriptor /FontName /ABCDEF+Garamond-Italic /Flags 64 /ItalicAngle -12 >> >>"
        )
        fonts += f" /F4 {f4} 0 R"
    xobjects = ""
    if form is not None:
        x1 = p.stream(form.encode("latin-1"), f" /Type /XObject /Subtype /Form /BBox [0 0 612 792] /Resources << /Font << {fonts} >> >>")
        xobjects = f" /XObject << /X1 {x1} 0 R >>"
    pages_id = len(p.objects) + 2 * len(pages) + 1
    kids = []
    for content in pages:
        c = p.stream(content.encode("latin-1"), compress=compress)
        kids.append(p.add(f"<< /Type /Page /Parent {pages_id} 0 R /MediaBox [0 0 612 792] /Contents {c} 0 R /Resources << /Font << {fonts} >>{xobjects} >> >>"))
    assert p.add(f"<< /Type /Pages /Kids [{' '.join(f'{k} 0 R' for k in kids)}] /Count {len(kids)} >>") == pages_id
    root = p.add(f"<< /Type /Catalog /Pages {pages_id} 0 R >>")
    return p.build(root)


def wrapped(text, width=70):
    lines, line = [], ""
    for word in text.split():
        if line and len(line) + 1 + len(word) > width:
            lines.append(line)
            line = word
        else:
            line = f"{line} {word}".strip()
    return lines + ([line] if line else [])


def latin1(text):
    return text.encode("latin-1", "replace").decode("latin-1")


def pdf_seeds(all_texts):
    plain = [latin1(t) for t, mcgill in all_texts if not mcgill]
    seeds = {}
    for i in range(0, min(len(plain), 120), 12):
        body = " ".join(plain[i : i + 6])
        content = text_lines(wrapped(body))
        seeds[f"corpus-{i:04}"] = pdf_doc([content], compress=i % 24 == 0)
    seeds["italic-runs"] = pdf_doc([text_lines([
        [("/F2", "Roe v. Wade"), ("/F1", ", 410 U.S. 113, 164 (1973).")],
        [("/F1", "See "), ("/F3", "Brown v. Bd. of Educ."), ("/F1", ", 347 U.S. 483 (1954).")],
    ])])
    seeds["tj-kerning"] = pdf_doc(["BT /F1 12 Tf 72 720 Td [(Doe) -250 (v.) -250 (Roe,) -3000 (400) 120 ( F.3d 100 \\(7th Cir. 2005\\).)] TJ "
                                   "0 -14 Td 2 Tc 1.5 Tw 110 Tz (Id. at 105.) ' ET"])
    underline = text_lines(["Palsgraf v. Long Island R.R., 248 N.Y. 339 (1928)."]) + "\n72 717.5 150 0.6 re f\n"
    seeds["underline"] = pdf_doc([underline])
    footnote = (
        text_lines(wrapped("The rule is settled. " + plain[7]) + ["See note."])
        + "\nBT /F1 7 Tf 300 664 Td 4 Ts (1) Tj ET\n"
        + text_lines(["1 Id. at 165; see also Casey, 505 U.S. at 833."], size=9, y=80, leading=10)
    )
    seeds["footnote"] = pdf_doc([footnote])
    furniture = []
    for n in range(1, 4):
        lines = wrapped(" ".join(plain[n * 10 : n * 10 + 5]))
        furniture.append(
            text_lines(["SMITH v. JONES - BRIEF OF APPELLANT"], size=10, y=760)
            + "\n" + text_lines(lines) + "\n"
            + text_lines([str(n)], size=10, x=300, y=30)
        )
    seeds["furniture"] = pdf_doc(furniture)
    columns = text_lines(wrapped(" ".join(plain[40:44]), width=34), x=72) + "\n" + text_lines(wrapped(" ".join(plain[44:48]), width=34), x=330)
    seeds["columns"] = pdf_doc([columns])
    seeds["form-xobject"] = pdf_doc(["q 1 0 0 1 0 -100 cm /X1 Do Q /X1 Do"], form=text_lines(["Marbury v. Madison, 5 U.S. (1 Cranch) 137 (1803)."]))
    seeds["differences-tounicode"] = pdf_doc(["BT /F4 12 Tf 72 720 Td <010203> Tj /F1 12 Tf ( v. Wade, 410 U.S. 113 \\(1973\\); 42 U.S.C. ) Tj /F4 12 Tf <05> Tj /F1 12 Tf ( 1983.) Tj ET"], differences=True)
    seeds["compressed"] = pdf_doc([text_lines(wrapped(" ".join(plain[60:66])))], compress=True)
    seeds["empty-page"] = pdf_doc(["q Q"])
    return seeds


# ---------------------------------------------------------------------------
# CourtListener
# ---------------------------------------------------------------------------

# fuzz_targets/lookup_answer.rs's keys, in the order it sends them.
ANSWER_KEYS = ["347 U.S. 483", "410 U.S. 113", "505 U.S. 833", "12 F.3d 1", "400 F.3d 100", "248 N.Y. 339"]


def batch_offsets(keys):
    """`render_batch`: where each key starts, in characters, in the text sent."""
    out, at = {}, 0
    for k in keys:
        out[k] = at
        at += len(k) + 2
    return out


def parallel(cite):
    """`35 L. Ed. 2d 147` as CourtListener's volume, reporter and page."""
    volume, rest = cite.split(" ", 1)
    reporter, page = rest.rsplit(" ", 1)
    return {"volume": volume, "reporter": reporter, "page": page}


def cluster(name, date, url, cites, approximate=False):
    return {
        "case_name": name,
        "case_name_full": "",
        "case_name_short": "",
        "date_filed": date,
        "date_filed_is_approximate": approximate,
        "absolute_url": url,
        "citations": [parallel(c) for c in cites],
    }


def item(key, status, offsets, clusters=(), error="", start=None):
    return {
        "citation": key,
        "normalized_citations": [key],
        "start_index": offsets[key] if start is None else start,
        "end_index": (offsets[key] if start is None else start) + len(key),
        "status": status,
        "error_message": error,
        "clusters": list(clusters),
    }


ROE = cluster("Roe v. Wade", "1973-01-22", "/opinion/108713/roe-v-wade/", ["410 U.S. 113", "93 S. Ct. 705", "35 L. Ed. 2d 147"])
BROWN = cluster("Brown v. Board of Education", "1954-05-17", "https://www.courtlistener.com/opinion/105221/brown-v-board-of-education/", ["347 U.S. 483", "74 S. Ct. 686", "98 L. Ed. 873", "53 Ohio Op. 326", "38 A.L.R. 2d 1180"])
CASEY = cluster("Planned Parenthood of Southeastern Pa. v. Casey", "1992-06-29", "/opinion/112786/planned-parenthood-v-casey/", ["505 U.S. 833", "112 S. Ct. 2791"])
PALSGRAF = cluster("Palsgraf v. Long Island R.R. Co.", "1928-05-29", "/opinion/3584960/palsgraf-v-long-island-r-r-co/", ["248 N.Y. 339", "162 N.E. 99"])


def lookup_answer_seeds():
    o = batch_offsets(ANSWER_KEYS)
    found = [
        item("347 U.S. 483", 200, o, [BROWN]),
        item("410 U.S. 113", 200, o, [ROE]),
        item("505 U.S. 833", 300, o, [CASEY, dict(CASEY, case_name="Casey v. Planned Parenthood", date_filed="1991", date_filed_is_approximate=True)]),
        item("12 F.3d 1", 404, o),
        item("400 F.3d 100", 400, o, error="Unable to find reporter F.3d."),
        item("248 N.Y. 339", 200, o, [PALSGRAF], start=99999),
    ]
    seeds = {
        "found": "200\n" + json.dumps(found, ensure_ascii=False),
        "by-citation-string": "200\n" + json.dumps([dict(i, start_index=10_000) for i in found]),
        "empty-list": "200\n[]",
        "item-throttled": "200\n" + json.dumps([item("410 U.S. 113", 429, o, error="Too many citations requested.")]),
        "item-500": "200\n" + json.dumps([item("410 U.S. 113", 500, o)]),
        "hostile-cluster": "200\n" + json.dumps([item("410 U.S. 113", 200, o, [dict(ROE, case_name="\u001b[31mRoe\u001b[0m v.\nWade" + "x" * 320, absolute_url="https://evil.example\\@www.courtlistener.com/x", date_filed="19x3")])]),
        "foreign-url": "200\n" + json.dumps([item("410 U.S. 113", 200, o, [dict(ROE, absolute_url="https://www.courtlistener.com.evil.example/opinion/1/")])]),
        "throttle-retry-after": "429 retry=30\n{}",
        "throttle-date": "429 retry=2026-10-26T12:00:00+05:30 now=1793000000\n{}",
        "throttle-wait-until": '429 now=1793000000\n{"wait_until": "2026-10-26T12:34:56.789012-05:00"}',
        "throttle-prose": '429\n{"detail": "Request was throttled. Expected available in 42 seconds."}',
        "throttle-error-message": '429\n{"error_message": "Rate limit exceeded: try again in 5 seconds"}',
        "throttle-silent": "429\nToo Many Requests",
        "html-error": "502\n<html><head><title>502 Bad Gateway</title></head><body>" + "nginx " * 60 + "\u001b]8;;x\u0007</body></html>",
        "unauthorized": '401\n{"detail": "Invalid token."}',
        "not-json": "200\nnot json at all",
    }
    return {k: v.encode("utf-8") for k, v in seeds.items()}


SESSION_DOCS = [
    "Roe v. Wade, 410 U.S. 113, 164 (1973). Brown v. Bd. of Educ., 347 U.S. 483 (1954). Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005).",
    "Planned Parenthood v. Casey, 505 U.S. 833 (1992); see Palsgraf v. Long Island R.R., 248 N.Y. 339 (1928).",
    "Smith v. Jones, 410 U.S. 113 (1980), was wrongly decided. Id. at 120.",
]


def session_keys(doc):
    keys = re.findall(r"(\d+) (U\.S\.|F\.3d|N\.Y\.) (\d+)", doc)
    keys = sorted(set((int(v), rep, int(p)) for v, rep, p in keys))
    return [f"{v} {rep} {p}" for v, rep, p in keys]


def lookup_session_seeds():
    by_key = {"347 U.S. 483": BROWN, "410 U.S. 113": ROE, "505 U.S. 833": CASEY, "248 N.Y. 339": PALSGRAF}
    seeds = {}
    for n, doc in enumerate(SESSION_DOCS):
        keys = session_keys(doc)
        o = batch_offsets(keys)
        items = [item(k, 200, o, [by_key[k]]) if k in by_key else item(k, 404, o) for k in keys]
        answer = "200\n" + json.dumps(items)
        seeds[f"doc{n}-found"] = SEP.join([doc, answer])
        seeds[f"doc{n}-throttled"] = SEP.join([doc, "429 retry=1\n{}", '429\n{"detail": "Expected available in 3 seconds."}', answer])
        seeds[f"doc{n}-over-budget"] = SEP.join([doc, "429 retry=3600\n{}"])
        seeds[f"doc{n}-mismatch"] = SEP.join([doc, "200\n" + json.dumps([item(k, 200, o, [CASEY]) for k in keys])])
        seeds[f"doc{n}-ambiguous"] = SEP.join([doc, "200\n" + json.dumps([item(k, 300, o, [ROE, BROWN]) for k in keys])])
        seeds[f"doc{n}-redirect"] = SEP.join([doc, "302\n"])
    return {k: v.encode("utf-8") for k, v in seeds.items()}


def case_name_seeds():
    pairs = [
        ("Roe v. Wade", "Roe v. Wade"),
        ("Brown v. Bd. of Educ.", "Brown v. Board of Education of Topeka"),
        ("Chevron U.S.A. Inc. v. NRDC", "Chevron, U.S.A., Inc. v. Natural Resources Defense Council, Inc."),
        ("Doe v. Roe", "Roe v. Wade"),
        ("Sebelius v. Hobby Lobby", "Burwell v. Hobby Lobby Stores, Inc."),
        ("In re Smith", "Smith v. Jones"),
        ("United States v. Nixon", "U.S. v. Nixon"),
        ("People v. Smith", "State v. Smith"),
        ("NAACP v. Alabama ex rel. Patterson", "National Association for the Advancement of Colored People v. Alabama"),
        ("Dep't of Educ. v. Brown", "Department of Education v. Brown"),
        ("Bd. of Trs. v. Fox", "Board of Trustees of State University of New York v. Fox"),
        ("Commonwealth v. O’Brien", "COMMONWEALTH v. O'BRIEN"),
        ("Müller v. Böhm", "Muller v. Bohm"),
        ("Ex parte Young", "Young, Ex parte"),
        ("R v Latimer", "R. v. Latimer"),
        ("Smith", ""),
        ("v.", "v. v. v."),
    ]
    return {f"pair{i:02}": f"{a}\n{b}".encode("utf-8") for i, (a, b) in enumerate(pairs)}


# ---------------------------------------------------------------------------
# URLs and links
# ---------------------------------------------------------------------------

URLS = [
    "https://www.courtlistener.com/api/rest/v4/citation-lookup/",
    "HTTPS://WWW.COURTLISTENER.COM/api/",
    "https://www.courtlistener.com:443/api/",
    "https://www.courtlistener.com:8443/api/",
    "https://user@www.courtlistener.com/",
    "https://www.courtlistener.com@evil.example/",
    "https://evil.example\\@www.courtlistener.com/",
    "https://evil.example#@www.courtlistener.com/",
    "https://evil.example?@www.courtlistener.com/",
    "https://www.courtlistener.com.evil.example/",
    "https:///www.courtlistener.com/",
    "http://localhost:8000/api/",
    "http://127.0.0.1@evil.example/",
    "http://[::1]:8000/",
    "http://evil.example/",
    "ftp://www.courtlistener.com/",
    "https://graph.microsoft.com/v1.0/me/drive/root/children",
    "https://graph.microsoft.com",
    "https://graph.microsoft.com#frag",
    "https://graph.microsoft.com?x=1",
    "https://graph.microsoft.com.evil.example/",
    "https://graph.microsoft.com:443/v1.0/",
    "https://graph.microsoft.us/v1.0/me",
    "https://www.googleapis.com/drive/v3/files?q=x",
    "https://www.googleapis.com\t/drive/",
    "http://127.0.0.1:8787/drive/v3/files",
    "http://localhost:8788/v1.0/me",
    "https://contoso.sharepoint.com/_layouts/15/download.aspx?tempauth=abc",
]

LINKS = [
    "https://docs.google.com/document/d/1Kx9abcdefghijklmnop/edit?usp=sharing",
    "https://docs.google.com/spreadsheets/d/1Kx9abcdefghijklmnop/edit#gid=0",
    "https://drive.google.com/file/d/1Kx9abcdefghijklmnop/view",
    "https://drive.google.com/drive/folders/0B1Kx9folderabcdef",
    "https://drive.google.com/drive/u/0/folders/0B1Kx9folderabcdef",
    "https://drive.google.com/open?id=1Kx9abcdefghijklmnop",
    "https://drive.google.com/uc?export=download&id=1Kx9abcdefghijklmnop",
    "http://user@docs.google.com/document/d/1Kx9abcdefghijklmnop/",
    "https://contoso.sharepoint.com/:w:/r/sites/Litigation/Shared%20Documents/Brief.docx?d=w123&csf=1",
    "https://contoso-my.sharepoint.com/personal/ana_contoso_com/Documents/Reply.docx",
    "https://contoso.sharepoint.com/sites/Litigation/Shared%20Documents/Forms/AllItems.aspx",
    "https://1drv.ms/w/s!AbCdEfGh12345",
    "https://onedrive.live.com/?cid=ABC&id=ABC%21123",
    "https://contoso.sharepoint.us/:b:/s/x/Ey",
    "motion to dismiss",
    "brief 2026 'reply' \"draft\"",
    "  ",
]


# ---------------------------------------------------------------------------
# Drive and Graph
# ---------------------------------------------------------------------------


def j(v):
    return json.dumps(v, ensure_ascii=False)


G_DOC = {"id": "1Kx9abcdefghij", "name": "Motion to Dismiss — Draft 4", "mimeType": "application/vnd.google-apps.document",
         "modifiedTime": "2026-09-23T14:02:11.000Z", "lastModifyingUser": {"displayName": "R. Okafor"},
         "webViewLink": "https://docs.google.com/document/d/1Kx9abcdefghij/edit", "version": "412", "driveId": "0AB", "parents": ["0AB"]}
G_DOCX = {"id": "1Docxabcdefghij", "name": "Reply.docx", "size": "397312",
          "mimeType": "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "headRevisionId": "0B7"}
G_PDF = {"id": "1Pdfabcdefghijk", "name": "Opinion.pdf", "mimeType": "application/pdf", "size": "88000"}
G_MD = {"id": "1Mdabcdefghijkl", "name": "notes", "mimeType": "text/markdown", "size": "1200"}
G_SHEET = {"id": "1Sheetabcdefghi", "name": "Damages", "mimeType": "application/vnd.google-apps.spreadsheet"}
G_FOLDER = {"id": "0B1Kx9folderabc", "name": "Matter 123", "mimeType": "application/vnd.google-apps.folder"}

M_DOCX = {"id": "01ABC", "name": "Motion to Dismiss — Reply.docx", "size": 397312, "lastModifiedDateTime": "2026-09-22T17:41:03Z",
          "lastModifiedBy": {"user": {"displayName": "Ana Ferreira"}},
          "webUrl": "https://contoso.sharepoint.com/sites/Litigation/Shared%20Documents/Matter%20123/Reply.docx",
          "cTag": "\"c:{9F8},1\"", "eTag": "\"{9F8},4\"",
          "file": {"mimeType": "application/vnd.openxmlformats-officedocument.wordprocessingml.document"},
          "parentReference": {"driveId": "b!xyz", "driveType": "documentLibrary", "path": "/drives/b!xyz/root:/Matter%20123"},
          "@microsoft.graph.downloadUrl": "https://contoso.sharepoint.com/_layouts/15/download.aspx?tempauth=abc"}
M_PDF = {"id": "01PDF", "name": "Order.pdf", "size": 52000, "file": {"mimeType": "application/pdf"},
         "parentReference": {"driveId": "b!me", "driveType": "business"}}
M_FOLDER = {"id": "01FOLD", "name": "Filed", "folder": {"childCount": 3}, "parentReference": {"driveId": "b!me", "driveType": "personal", "path": "/drive/root:"}}
M_REMOTE = {"id": "local", "name": "Reply.docx", "remoteItem": {"id": "remote", "name": "Reply.docx", "file": {},
            "parentReference": {"driveId": "other", "driveType": "documentLibrary"}}}
M_SITES = {"value": [{"id": "contoso.sharepoint.com,1,2", "displayName": "Litigation", "webUrl": "https://contoso.sharepoint.com/sites/Litigation"}]}
M_DRIVES = {"value": [{"id": "b!lib", "name": "Shared Documents", "driveType": "documentLibrary", "webUrl": "https://contoso.sharepoint.com/sites/Litigation/Shared%20Documents"}]}

ERRORS = [
    '401\n{"error": {"code": "InvalidAuthenticationToken", "message": "Access token has expired."}}',
    '403 retry=2\n{"error": {"code": "rateLimitExceeded", "message": "slow down"}}',
    '403\n{"error": {"errors": [{"reason": "exportSizeLimitExceeded"}], "message": "This file is too large to be exported."}}',
    "404\n{}",
    "429 retry=0\n",
    "503 retry=3601\n",
    '500\n{"error": {"code": "generalException", "message": "\u001b[2J"}}',
    "302\n",
]


def connect_answer_seeds():
    seeds = {
        "google-root": SEP.join(["backend=google hint=google-drive place=google-root",
                                 "200\n" + j({"files": [G_FOLDER, G_DOC, G_DOCX, G_PDF, G_MD, G_SHEET], "nextPageToken": "tok&en=1#x"})]),
        "google-search": SEP.join(["backend=google", "200\n" + j({"files": [G_DOC, {"name": "no id"}]})]),
        "google-shared-drives": SEP.join(["backend=google place=google-shared-drives", "200\n" + j({"drives": [{"id": "0AB", "name": "Litigation"}, {"name": "x"}]})]),
        "microsoft-root": SEP.join(["backend=microsoft hint=onedrive place=microsoft-root",
                                    "200\n" + j({"value": [M_FOLDER, M_DOCX, M_PDF, M_REMOTE], "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/drive/root/children?$skiptoken=X"})]),
        "microsoft-shared": SEP.join(["backend=microsoft hint=onedrive place=microsoft-shared-with-me", "200\n" + j({"value": [M_REMOTE]})]),
        "microsoft-sites": SEP.join(["backend=microsoft hint=sharepoint place=microsoft-sites", "200\n" + j(M_SITES)]),
        "microsoft-site-drives": SEP.join(["backend=microsoft hint=sharepoint place=microsoft-site-drives", "200\n" + j(M_DRIVES)]),
        "microsoft-folder": SEP.join(["backend=microsoft hint=sharepoint place=microsoft-folder", "200\n" + j({"value": [M_DOCX, M_FOLDER]})]),
        "microsoft-search": SEP.join(["backend=microsoft hint=onedrive",
                                      "200\n" + j({"value": [{"hitsContainers": [{"hits": [{"hitId": "1", "resource": M_DOCX}, {"hitId": "2", "resource": M_PDF}]}]}]})]),
        "errors": SEP.join(["backend=microsoft"] + ERRORS),
        "errors-google": SEP.join(["backend=google place=google-folder"] + ERRORS),
    }
    return {k: v.encode("utf-8") for k, v in seeds.items()}


def connect_machine_seeds():
    g_link = "https://docs.google.com/document/d/1Kx9abcdefghij/edit"
    m_link = "https://contoso.sharepoint.com/:w:/r/sites/Litigation/Shared%20Documents/Reply.docx?d=w1"
    seeds = {
        "open-google-doc": [f"machine=open-link link={g_link}", "200\n" + j(G_DOC), "200 bytes=4096\n"],
        "open-google-throttled": [f"machine=open-link link={g_link} wait=3000", "429 retry=1\n", "200\n" + j(G_DOCX), "503 retry=1\n", "200 bytes=397312\n"],
        "open-google-too-large": [f"machine=open-link link={g_link} bytes=1000", "200\n" + j(G_DOCX)],
        "open-google-cut-off": [f"machine=open-link link={g_link} bytes=1000", "200\n" + j(dict(G_DOCX, size="10")), "200 bytes=1000 over\n"],
        "open-google-pdf": [f"machine=open-link link={g_link} pdf", "200\n" + j(G_PDF), "200 bytes=88000\n"],
        "open-google-pdf-cli": [f"machine=open-link link={g_link}", "200\n" + j(G_PDF)],
        "open-google-sheet": [f"machine=open-link link={g_link}", "200\n" + j(G_SHEET)],
        "open-google-export-too-large": [f"machine=open-link link={g_link}", "200\n" + j(G_DOC), '403\n{"error": {"errors": [{"reason": "exportSizeLimitExceeded"}]}}'],
        "describe-google-folder": ["machine=describe link=https://drive.google.com/drive/folders/0B1Kx9folderabc", "200\n" + j(G_FOLDER)],
        "open-microsoft": [f"machine=open-link link={m_link}", "200\n" + j(M_DOCX), "200 bytes=397312\n"],
        "open-microsoft-no-download-url": [f"machine=open-link link={m_link} loopback", "200\n" + j({k: v for k, v in M_DOCX.items() if not k.startswith("@")}), "200 bytes=397312\n"],
        "open-microsoft-folder": [f"machine=open-link link={m_link}", "200\n" + j(M_FOLDER)],
        "open-entry-google": ["machine=open-entry entry=0 refresh", "200\n" + j(G_DOCX), "200 bytes=4096\n"],
        "open-entry-onedrive": ["machine=open-entry entry=1", "200\n" + j(M_DOCX), "200 bytes=4096\n"],
        "open-entry-sharepoint-pdf": ["machine=open-entry entry=5 pdf", "200\n" + j(M_PDF), "200 bytes=52000\n"],
        "list-google-root": ["machine=list root=0 pages=2", "200\n" + j({"files": [G_DOC, G_FOLDER], "nextPageToken": "p2"}), "429 retry=1\n",
                             "200\n" + j({"files": [G_PDF], "nextPageToken": "p3"})],
        "list-google-shared": ["machine=list root=1", "200\n" + j({"drives": [{"id": "0AB", "name": "Litigation"}]})],
        "list-onedrive": ["machine=list root=2", "200\n" + j({"value": [M_DOCX, M_FOLDER], "@odata.nextLink": "https://graph.microsoft.com/v1.0/next"}), "200\n" + j({"value": [M_PDF]})],
        "list-onedrive-foreign-next": ["machine=list root=2", "200\n" + j({"value": [M_DOCX], "@odata.nextLink": "https://evil.example/v1.0/next"}), "200\n" + j({"value": []})],
        "list-sites": ["machine=list root=4", "200\n" + j(M_SITES)],
        "walk-google": ["machine=walk root=0 docs=3 depth=2",
                        "200\n" + j({"files": [G_FOLDER, G_DOC, G_PDF, G_SHEET]}),
                        "200\n" + j({"files": [dict(G_FOLDER, id="0B2nested0000"), G_DOCX, G_MD]}),
                        "200\n" + j({"files": [G_DOCX, G_DOCX, G_DOCX]})],
        "walk-onedrive": ["machine=walk root=2 pdf docs=10",
                          "200\n" + j({"value": [M_FOLDER, M_DOCX], "@odata.nextLink": "https://graph.microsoft.com/v1.0/p2"}),
                          "200\n" + j({"value": [M_PDF]}),
                          "404\n{}"],
        "walk-sites": ["machine=walk root=4 depth=3", "200\n" + j(M_SITES), "200\n" + j(M_DRIVES), "200\n" + j({"value": [M_DOCX]})],
        "walk-throttled": ["machine=walk root=0 wait=2000", "429 retry=1\n", "429 retry=1\n", "429 retry=1\n"],
    }
    return {k: SEP.join(v).encode("utf-8") for k, v in seeds.items()}


# ---------------------------------------------------------------------------
# Configuration
# ---------------------------------------------------------------------------


def config_seeds():
    catalog = tomllib.loads((ROOT / "crates/recite-core/src/data/catalog.toml").read_text(encoding="utf-8"))
    ids = [r["id"] for r in catalog.get("rule", [])]
    seeds = {
        "example": (ROOT / "recite.example.toml").read_text(encoding="utf-8"),
        "empty": "",
        "mcgill-academic": '[general]\nschema = "mcgill"\ndocument_type = "academic"\n',
        "bluebook-court": '[general]\nschema = "bluebook"\ndocument_type = "court"\n[authority]\ncourt = "9th Cir."\n',
        "indigo-options": '[general]\nschema = "indigo"\n[options]\nseries_year_tolerance = 0\nus_volume_year_tolerance = 100\n'
                          "id_max_block_gap = 0\nblock_quote_word_threshold = 1\nquotation_min_words_for_pincite = 0\n"
                          "official_reporter_lag_years = 0\nrequire_citation_context = false\ncurrent_year = 1900\n",
        "docx": '[docx]\ninclude_headers = true\ninclude_footers = true\ninclude_comments = true\ntracked_changes = "reject"\nmax_uncompressed_bytes = 1\n',
        "lookup": '[lookup]\nenabled = true\nurl = "https://evil.example/api/"\ntimeout_ms = 1\nmax_wait_ms = 0\n',
        "connect": '[connect]\ngoogle = true\nmicrosoft = true\ngoogle_api = "https://www.googleapis.com"\nmicrosoft_graph = "https://graph.microsoft.us"\n',
        "severity-error": "[severity]\n" + "".join(f'"{i}" = "error"\n' for i in ids),
        "severity-off": "[severity]\n" + "".join(f'"{i}" = "off"\n' for i in ids[::2]),
        "schema-rules": "[schema_rules]\n" + "".join(f'"{i}" = "R{n}.{n}(a)"\n' for n, i in enumerate(ids[:20])),
        "reporters": (
            '[[reporters]]\nabbrev = "Wn.2d"\nname = "Washington Reports, Second Series"\nfamily = "wn"\nseries = 2\n'
            'start = 1939\nend = 2024\nmax_volume = 200\nkind = "official"\njurisdiction = "wa"\n'
            'court_classes = ["state-high"]\ncourt_required = false\nimplies_court = "Wash."\n'
            '[[reporters]]\nabbrev = "F.(*)+?[3d"\nname = "Metacharacters"\n'
            '[[courts]]\nabbrev = "Wash. Ct. App. Div. 1"\nname = "Washington Court of Appeals, Division One"\n'
            'class = "state-inter"\njurisdiction = "state"\nplace = "wa"\ncircuit = "9th Cir."\nappeals_to = "Wash."\n'
            'adopted_by = ["9th Cir."]\nsubject = "criminal"\nprior_panels_bind = true\ninter_binds_statewide = false\n'
            '[authority]\ncourt = "Wash. Ct. App. Div. 1"\n'
        ),
    }
    return {k: v.encode("utf-8") for k, v in seeds.items()}


# ---------------------------------------------------------------------------
# Readings and edits
# ---------------------------------------------------------------------------


def reading_seeds(all_texts):
    seeds = {}
    plain = [t for t, mcgill in all_texts if not mcgill]
    for i in range(0, len(plain), 8):
        blocks = []
        for n, text in enumerate(plain[i : i + 3]):
            spans = []
            for m in CASE_NAME.finditer(text):
                start = len(text[: m.start()].encode("utf-8"))
                spans.append(f"{start}:{start + len(m.group(1).encode('utf-8'))}:{1 if n % 2 == 0 else 4}")
            head = f"page={1 + n // 2}" + (f" note={n}" if n == 2 else "")
            if spans:
                head += " spans=" + ",".join(spans)
            blocks.append(f"{head}\n{text}")
        seeds[f"corpus-{i:04}"] = SEP.join(blocks)
    seeds["bad-spans"] = SEP.join([
        "page=1 spans=5:3:1,0:999:4,1:2:1,0:4:1,2:6:9,0:0:1\n§ 1983 — Roe v. Wade, 410 U.S. 113 (1973).",
        "page=2 note=1 spans=0:3:15\nId.",
        "page=4294967295 note=\nSmith, supra note 1, at 5.",
    ])
    return {k: v.encode("utf-8") for k, v in seeds.items()}


def apply_seeds(all_texts):
    seeds = {}
    plain = [t for t, mcgill in all_texts if not mcgill] + MULTIBYTE
    for i, text in enumerate(plain[::6]):
        edits = []
        for m in re.finditer(r"F\.3rd|\bv\b|et al\.|§(?=\d)|, (?=\()|The ", text):
            s = utf16_len(text[: m.start()])
            e = s + utf16_len(m.group(0))
            fix = {"F.3rd": "F.3d", "v": "v.", "et al.": "", "§": "§ ", ", ": " ", "The ": ""}[m.group(0)]
            edits.append(f"0 {s} {e}\n{fix}")
        if not edits:
            edits.append("0 0 0\nSee ")
            end = utf16_len(text)
            edits.append(f"0 {end} {end}\n Id.")
        selector = bytes([i % 2])
        document = markdown_of(text) if i % 2 else text
        seeds[f"corpus-{i:04}"] = selector + SEP.join([document] + edits).encode("utf-8")
    return seeds


# ---------------------------------------------------------------------------
# Writing it out
# ---------------------------------------------------------------------------


def lint_configured_seeds(all_texts):
    seeds = {}
    for i, (text, mcgill) in enumerate(all_texts):
        bits = (i * 37) % 256
        if mcgill:
            bits |= 3
        elif bits & 3 == 3:
            bits &= ~1
        body = markdown_of(text) if bits & 128 else text
        seeds[f"corpus-{i:04}"] = bytes([bits]) + body.encode("utf-8")
    return seeds


def corpora():
    all_texts = texts()
    plain = {f"corpus-{i:04}": t.encode("utf-8") for i, (t, _) in enumerate(all_texts)}
    # The guide's examples joined by " ... " are two paragraphs, so that a short form has
    # its antecedent; as a document, they should be.
    joined = "\n\n".join(t for t, _ in all_texts[:200])
    plain["joined-200"] = joined.replace(" ... ", "\n\n").encode("utf-8")
    plain.update({f"multibyte-{i}": t.encode("utf-8") for i, t in enumerate(MULTIBYTE)})
    markdown = {k: markdown_of(v.decode("utf-8")).encode("utf-8") for k, v in plain.items()}
    markdown["structure"] = (
        "# Argument\n\n## I. The claim\n\n> *Roe v. Wade*, 410 U.S. 113, 164 (1973).\n\n"
        "1. See *Brown v. Bd. of Educ.*, 347 U.S. 483 (1954).\n2. _Id._ at 495.[^1]\n\n"
        "- **Bold** `code 42 U.S.C. § 1983` [link](https://x.example)\n\n```\nDoe v. Roe, 1 U.S. 1\n```\n\n"
        "[^1]: *Casey*, 505 U.S. at 833.\n\n---\n\n***Nested _emphasis_ v. Wade***, 410 U.S. 113 (1973).\n"
    ).encode("utf-8")

    return {
        "lint_plain": plain,
        "lint_markdown": markdown,
        "lint_configured": lint_configured_seeds(all_texts),
        "config": config_seeds(),
        "docx": docx_seeds(all_texts),
        "docx_parts": docx_part_seeds(all_texts),
        "apply": apply_seeds(all_texts),
        "lookup_answer": lookup_answer_seeds(),
        "lookup_session": lookup_session_seeds(),
        "case_names": case_name_seeds(),
        "url_policy": {f"url{i:02}": u.encode("utf-8") for i, u in enumerate(URLS)},
        "connect_link": {f"link{i:02}": u.encode("utf-8") for i, u in enumerate(LINKS)},
        "connect_answers": connect_answer_seeds(),
        "connect_machine": connect_machine_seeds(),
        "pdf": pdf_seeds(all_texts),
        "reading": reading_seeds(all_texts),
        # The page's entry point lints each input twice and rewrites it, so a third of the
        # texts: enough to reach every rule, without spending a short run's whole budget
        # replaying the corpus.
        "wasm_lint": {k: v for n, (k, v) in enumerate(plain.items()) if n % 3 == 0 or k.startswith("multibyte")},
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--out", default=str(ROOT / "fuzz/corpus"))
    ap.add_argument("targets", nargs="*")
    args = ap.parse_args()

    out = pathlib.Path(args.out)
    all_corpora = corpora()
    unknown = set(args.targets) - set(all_corpora)
    if unknown:
        sys.exit(f"no such fuzz target: {', '.join(sorted(unknown))}")
    for target, seeds in all_corpora.items():
        if args.targets and target not in args.targets:
            continue
        d = out / target
        d.mkdir(parents=True, exist_ok=True)
        for old in d.glob("seed-*"):
            old.unlink()
        for name, data in seeds.items():
            (d / f"seed-{name}").write_bytes(data)
        print(f"{target:16} {len(seeds):5} seeds")


if __name__ == "__main__":
    main()
