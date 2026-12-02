#!/usr/bin/env python3
"""Write public/samples/sample-brief.docx.

Kept as a script rather than a checked-in binary for the same reason recite's own docx
tests build their fixtures programmatically: a reader can see exactly what is in the file,
including which case names are italicised, which is half of what the sample demonstrates.

The text is a plausible memorandum in support of a motion, seeded with citation errors of
every kind recite reports — and with a good number of *correct* citations, so that a
first-time visitor can see the linter staying quiet where nothing is wrong.
"""

import os
import zipfile

W = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'


def esc(text):
    return text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


def run(text, italic=False):
    props = "<w:rPr><w:i/></w:rPr>" if italic else ""
    return f'<w:r>{props}<w:t xml:space="preserve">{esc(text)}</w:t></w:r>'


def note_ref(note_id):
    return f'<w:r><w:footnoteReference w:id="{note_id}"/></w:r>'


def para(*parts):
    return "<w:p>" + "".join(parts) + "</w:p>"


def heading(text):
    return (
        '<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr>'
        f'<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">{esc(text)}</w:t></w:r></w:p>'
    )


# ── the brief ──────────────────────────────────────────────────────────────
# Each paragraph notes, for the reader of this script, what it is there to trigger.

BODY = [
    heading("ARGUMENT"),

    # Clean: correct citation, italicised, pincite within the opinion.
    para(run("Summary judgment is appropriate only where the record leaves no genuine "
             "dispute of material fact. "),
         run("Anderson v. Liberty Lobby, Inc.", italic=True),
         run(", 477 U.S. 242, 248 (1986). That standard is not met here."),
         note_ref(2)),

    # reporter-court-mismatch (error), reporter-series-year, case-name-not-italic.
    para(run("Respondent's reliance on Doe v. Roe, 400 F.2d 100, 105 (S.D.N.Y. 2005), is "
             "misplaced; the panel there addressed a question this Court has since "
             "resolved."),
         note_ref(3)),

    # signal-punctuation, case-name-versus (error), case-name-not-italic.
    para(run("See e.g. Smith vs. Jones, 550 U.S. 900, 905 (2007) (holding that the "
             "contract term was ambiguous).")),

    # code-abbreviation-form, section-symbol-missing (error).
    para(run("The disclosure obligation appears at 5 USC 552(a)(4)(B), and the "
             "implementing rule at 28 C.F.R. § 16.5.")),

    # pincite-before-first-page (error) and a stale-looking short form.
    para(run("Petitioner cites "),
         run("Roe v. Wade", italic=True),
         run(", 410 U.S. 113, 99 (1973), for a proposition the opinion does not contain."),
         note_ref(4)),

    # court-parenthetical-redundant: U.S. already identifies the Court.
    para(run("Compare "),
         run("Brown v. Board of Education", italic=True),
         run(", 347 U.S. 483, 495 (U.S. 1954), with the decision below.")),

    # court-abbreviation-form: the court is spelled out rather than abbreviated.
    para(run("The Ohio courts agree. "),
         run("State v. Wilkins", italic=True),
         run(", 145 N.E.3d 1002, 1009 (Supreme Court of Ohio 2019).")),

    # block-quote-required: a quotation past the threshold, left inline.
    para(run("As the court explained: “The purpose of the statute is to require "
             "agencies to disclose records to any person who requests them, subject only "
             "to the nine exemptions the Congress enumerated, and those exemptions are to "
             "be construed narrowly so that the general rule of disclosure, rather than "
             "the exception, governs the ordinary case before an agency and a reviewing "
             "court alike.” "),
         run("Dep't of the Air Force v. Rose", italic=True),
         run(", 425 U.S. 352, 361 (1976).")),

    # id-form (Id..), double-punctuation.
    para(run("Id.. at 366. The same reasoning controls here.")),

    # Clean: parallel citation with a pincite, correctly formed.
    para(run("Accord "),
         run("Fisher v. United States", italic=True),
         run(", 425 U.S. 391, 397 (1976); "),
         run("Couch v. United States", italic=True),
         run(", 409 U.S. 322, 328 (1973).")),

    # supra-not-italic and a supra short form.
    para(run("As noted supra, the question is one of statutory text, not policy."),
         note_ref(5)),

    # reporter-spacing (S.Ct. -> S. Ct.) and reporter-prefer-official.
    para(run("But see "),
         run("Ashcroft v. Iqbal", italic=True),
         run(", 129 S.Ct. 1937, 1949 (2009).")),

    # pincite-span-inverted plus an et-seq. statute.
    para(run("The relevant provisions are collected at 42 U.S.C. § 1983 et seq., and "
             "discussed at 1201-1198 of the record.")),
]

FOOTNOTES = {
    # Clean.
    2: [para(run("See also "), run("Celotex Corp. v. Catrett", italic=True),
             run(", 477 U.S. 317, 322 (1986)."))],
    # pincite-inverted-range (error) after an Id.
    3: [para(run("Id. at 105-102."))],
    # case-name-abbreviation, and a citation to an unknown reporter.
    4: [para(run("Compare Doe v. Board of Education of the City of New York, 12 Blarg. "
                 "44, 47 (2d Cir. 2011)."))],
    # id-not-italic and ibid.
    5: [para(run("Ibid. The point was conceded below."))],
}

SEPARATORS = (
    '<w:footnote w:id="0" w:type="separator"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>'
    '<w:footnote w:id="1" w:type="continuationSeparator">'
    '<w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>'
)

DOCUMENT = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    f'<w:document {W}><w:body>{"".join(BODY)}</w:body></w:document>'
)

NOTES = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    f'<w:footnotes {W}>{SEPARATORS}'
    + "".join(
        f'<w:footnote w:id="{i}">{"".join(paras)}</w:footnote>'
        for i, paras in sorted(FOOTNOTES.items())
    )
    + "</w:footnotes>"
)

CONTENT_TYPES = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/footnotes.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"""

ROOT_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"""

DOC_RELS = """<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes" Target="footnotes.xml"/>
<Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>"""

STYLES = (
    '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'
    f'<w:styles {W}>'
    '<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/>'
    "<w:rPr><w:b/></w:rPr></w:style></w:styles>"
)


def main():
    out = os.path.join(
        os.path.dirname(os.path.dirname(os.path.abspath(__file__))),
        "public", "samples", "sample-brief.docx",
    )
    os.makedirs(os.path.dirname(out), exist_ok=True)
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("[Content_Types].xml", CONTENT_TYPES)
        z.writestr("_rels/.rels", ROOT_RELS)
        z.writestr("word/document.xml", DOCUMENT)
        z.writestr("word/footnotes.xml", NOTES)
        z.writestr("word/styles.xml", STYLES)
        z.writestr("word/_rels/document.xml.rels", DOC_RELS)
    print(f"wrote {out} ({os.path.getsize(out)} bytes)")


if __name__ == "__main__":
    main()
