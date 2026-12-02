#!/usr/bin/env python3
"""Generate recite's Free Law Project data tables.

recite's own tables are curated against ALWD Appendix 1 and carry the metadata its
rules reason over -- which classes of court report to a reporter, which reporter is
preferred over which, what a series' final volume is. The Free Law Project's
reporters-db and courts-db carry none of that, but they are far broader, and they
record the spellings that appear in real filings and opinions.

So the two are kept apart. `reporters.toml` / `courts.toml` stay hand-written and
authoritative. This script writes `reporters_flp.toml` / `courts_flp.toml`, which hold
what the curated tables lack, marked `curated = false` so the rules that need ALWD
metadata skip them, and the variation spellings of reporters the curated table already
has -- which is what lets recite read `291 AD2d 298` and tell the writer it should be
`291 A.D.2d 298`.

Run it as:

    python3 tools/flp_import.py \
        --reporters-db PATH --reporters-db-version X.Y.Z \
        --courts-db    PATH --courts-db-version    X.Y.Z

where the paths are the `data/` directories of the two packages (`pip install
reporters-db courts-db`, or unpack a `pip download`). The versions are recorded in the
generated files; .github/workflows/ci.yml pins them and checks that a fresh run
reproduces what is checked in.
"""
from __future__ import annotations

import argparse
import json
import re
import sys
import tomllib
from collections import defaultdict
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
DATA = REPO / "crates" / "recite-core" / "src" / "data"

# ---------------------------------------------------------------------------
# Normalisation, mirroring crates/recite-core/src/data/normalise.rs::abbreviation_key
# ---------------------------------------------------------------------------

_DROP = set(".\t   \n\r ")


def abbreviation_key(s: str) -> str:
    out: list[str] = []
    chars = list(s)
    i = 0
    while i < len(chars):
        c = chars[i]
        if c in _DROP:
            i += 1
            continue
        if c in "’‘`":
            out.append("'")
            i += 1
            continue
        if c in "–—":
            out.append("-")
            i += 1
            continue
        if c.isspace():
            i += 1
            continue
        if c.isdigit() and i + 2 < len(chars):
            a, b = chars[i + 1].lower(), chars[i + 2].lower()
            if b == "d" and a in ("n", "r"):
                out.append(c)
                out.append("d")
                i += 3
                continue
        out.append(c.lower())
        i += 1
    return "".join(out)


# ---------------------------------------------------------------------------
# What is too dangerous to admit as a bare literal
#
# recite is a linter: a false positive tells a lawyer a correct citation is wrong,
# which is worse than a miss. These abbreviations are ordinary words, or so short that
# `12 A 34` in a table of figures would read as a citation, so they are not admitted
# from the FLP tables. A user who needs one adds it under [[reporters]] in recite.toml.
# ---------------------------------------------------------------------------

# Ordinary English words and given names that reporters-db uses as reporter
# abbreviations, chiefly the 19th-century nominative reporters named for their editor.
WORDLIKE = re.compile(
    r"^(?:"
    r"Bail|Bailey|Bee|Best|Black|Blackf|Brev|Brown|Bush|Cases|Chase|Cold|Cooke|Day|Duer"
    r"|Dyer|Free|Gill|Green|Hall|Hand|Hard|Harp|Head|Hill|Hoff|Hun|Johns|Jones|Keyes"
    r"|King|Law|Lee|Long|Love|Man|Marks|Martin|May|Mill|Mon|Moore|Morris|Murph|Nott"
    r"|Page|Park|Parker|Peck|Penn|Pike|Pope|Port|Post|Price|Read|Reed|Rice|Rich|Riley"
    r"|Ross|Rules|Russ|Sales|Sneed|Speers|Spencer|Stew|Story|Strange|Sumner|Swan|Taylor"
    r"|Term|Trials|Walker|Ward|Watts|West|White|Wills|Wilson|Winch|Wright|Young"
    r")$",
    re.IGNORECASE,
)


def significant(s: str) -> str:
    """The abbreviation with periods and spaces gone -- what actually has to be matched."""
    return re.sub(r"[.\s]", "", s)


def too_short(s: str) -> bool:
    """One or two significant characters, and no series ordinal to anchor it.

    `A.2d` is two characters plus an ordinal and is safe; a bare `A.` is not, because
    `10 A 15` appears in every table of figures ever filed.
    """
    core = significant(s)
    if re.search(r"\d(?:d|th|st|nd|rd)$", core, re.IGNORECASE):
        return False
    return len(core) <= 2


def unpunctuated_and_short(s: str) -> bool:
    """A variation with no periods and few letters: `US`, `NE`, `SW`, `ML`.

    Without a period these are indistinguishable from an abbreviation in prose, and the
    volume-page shape alone is not enough to tell them apart from a docket or a table.
    """
    if "." in s:
        return False
    core = significant(s)
    return len(core) <= 3 and not re.search(r"\d", core)


# A Lexis or Westlaw identifier, whatever reporters-db types it as. `Mich. App. LEXIS` is
# carried under cite_type "state", but `2009 Mich. App. LEXIS 1229` is an unreported
# decision found in a database (ALWD 19.14(b)), which recite already scans as one. Import
# it as a reporter and the reporter rules start prescribing the form of a database
# identifier.
DATABASE = re.compile(r"\b(?:LEXIS|WL|Westlaw|LX)\b")

# `12 Mar. 2019` is a date. reporters-db offers `Mar.` as a spelling of `A.K. Marsh.`, a
# Kentucky nominative reporter, and admitting it made every date in that form a citation.
MONTH = re.compile(
    r"^(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Sept|Oct|Nov|Dec)\.?$", re.IGNORECASE
)


# Short abbreviations admitted in spite of the length rules below, each measured against
# the 43,865-opinion CourtListener corpus: the number of times `<volume> <abbrev> <page>`
# occurs in the text, and the share of those eyecite also reads as a citation.
#
#   C.B.     307, 100%
#   O.O.     257, 100%, once its own 2d and 3d series are counted as themselves
#   O.O.2d   248, 100%
#   O.O.3d   268, 100%
#
# Each of these already reaches the scanner as an unrecognised reporter, so admitting it
# changes what recite KNOWS, not what it matches: `11 O.S. 41` was already read as a
# citation and reported as a reporter recite did not recognise.
# `O.S.` is NOT here, and the measurement is why it looked as though it should be. It
# scored 99.3% over the corpus, and the 0.7% is the Oklahoma Statutes — `68 O.S. 2358`,
# title 68 section 2358, whose number is shaped exactly like a page. A section with a
# letter in it (`22 O.S. 991b`) recite already refuses, but a bare one is indistinguishable
# from a volume and page of the Ohio State Reports. Admitting it meant offering to rewrite
# a correct Oklahoma statute into an Ohio case reporter, which is the one thing a linter
# must not do. It stays an unrecognised reporter, which says something true.
MEASURED_SHORT_BUT_SAFE = {
    "C.B.", "C. B.",
    "O.O.", "O. O.",
    "O.O.2d", "O.O. 2d",
    "O.O.3d", "O.O. 3d",
}


def dangerous(s: str) -> str | None:
    """Why `s` must not be admitted, or None if it is safe."""
    if not s or not s.strip():
        return "empty"
    if DATABASE.search(s):
        return "a database identifier, scanned as an unreported decision"
    if MONTH.match(s.strip()):
        return "a month abbreviation, which makes every date in that form a citation"
    if s.strip() in MEASURED_SHORT_BUT_SAFE:
        return None
    if too_short(s):
        return "one or two significant characters"
    if WORDLIKE.match(significant(s)) or WORDLIKE.match(s.strip().rstrip(".")):
        return "an ordinary English word or a personal name"
    if unpunctuated_and_short(s):
        return "unpunctuated and under four letters"
    # Collides with a code recite scans as a statute rather than a reporter.
    if abbreviation_key(s) in {"usc", "usca", "uscs", "cfr", "stat", "fedregister", "fr"}:
        return "a statutory code, scanned by the statute rules"
    # Collides with the back-reference keywords.
    if abbreviation_key(s) in {"id", "ibid", "supra", "infra"}:
        return "a back-reference keyword"
    if not re.match(r"^[A-Za-z0-9]", s):
        return "does not begin with a letter or digit"
    return None


# ---------------------------------------------------------------------------
# reporters-db
# ---------------------------------------------------------------------------

# reporters-db cite_type -> whether the entry is a case reporter recite should scan.
# `neutral` entries are public-domain citations with a shape of their own and are
# handled by the neutral-citation pattern, not by the volume-reporter-page one.
CITE_TYPES = {
    "federal": "federal",
    "state": "state",
    "state_regional": "state",
    "scotus_early": "federal",
    "specialty": None,
    # A Lexis or Westlaw identifier is not a reporter: `2015 U.S. Dist. LEXIS 123` is an
    # unreported decision found in a database, which recite already scans as one, and which
    # the reporter rules are meant to stay silent about. Importing these as reporters is
    # what makes `9.2(a)-(c) spacing` fire on a database identifier.
    "specialty_lexis": "SKIP",
    "specialty_west": "SKIP",
    # A public domain citation has a shape of its own; the neutral pattern scans it.
    "neutral": "SKIP",
}

# Editions reporters-db types `neutral` that are in fact cited volume-reporter-page. Empty
# today: `CIT` was the candidate, and it turns out not to need this — the curated table
# already holds `Ct. Int\'l Trade`, and reporters-db\'s `C.I.T.` variation of it reduces to
# the same key as `CIT`, so `24 CIT 851` resolves without importing anything.
NEUTRAL_BUT_PAGINATED: set[str] = set()


YEAR_VOLUME = re.compile(r"^(?:1[6-9]|20)\d{2}\s")


def volume_is_a_year(entry: dict) -> bool:
    """Whether this reporter numbers its volumes by year: `2023 NY Slip Op 51350`.

    Such a citation names itself — no sentence contains `2023 NY Slip Op 51350` by
    accident — which is what lets recite read one that has no case name in front of it,
    as New York and Ohio write them at the head of an opinion.
    """
    numbered = [x for x in (entry.get("examples") or []) if re.match(r"^\d", x)]
    # And the reporter has to follow the year. `2009 1359R (La.App. 1 Cir. 05/10/10)` opens
    # with a year, but `2009-1359R` is a Louisiana docket number and the court is inside
    # the parenthetical; nothing about that citation is volume-is-year.
    return bool(numbered) and all(
        YEAR_VOLUME.match(x) and not re.match(r"^\d{4}\s+\d", x) for x in numbered
    )


def year_of(v):
    if not v:
        return None
    m = re.match(r"^(\d{4})", str(v))
    return int(m.group(1)) if m else None


def toml_str(s: str) -> str:
    return json.dumps(s, ensure_ascii=False)


def toml_list(xs) -> str:
    return "[" + ", ".join(toml_str(x) for x in xs) + "]"


def load_curated():
    """The abbreviations the hand-written tables already claim, normalised."""
    reps, courts = set(), set()
    for name in ("reporters.toml", "reporters_ca.toml"):
        d = tomllib.loads((DATA / name).read_text())
        for r in d.get("reporter", []):
            reps.add(abbreviation_key(r["abbrev"]))
    for name in ("courts.toml", "courts_ca.toml"):
        d = tomllib.loads((DATA / name).read_text())
        for c in d.get("court", []):
            courts.add(abbreviation_key(c["abbrev"]))
            for a in c.get("aliases", []):
                courts.add(abbreviation_key(a))
    return reps, courts


def build_reporters(rdb: dict, curated: set[str]):
    """New reporter entries, and variation spellings for reporters we already have.

    A reporters-db key groups the series of one reporter -- `A.L.R.`, `A.L.R.2d`,
    `A.L.R.3d` all hang off `A.L.R.` -- which is the same grouping recite calls a
    `family`, so the key becomes the family name and each edition becomes a series.
    """
    new: list[dict] = []
    variations: dict[str, list[str]] = defaultdict(list)
    claimed: dict[str, str] = {}          # norm -> canonical it is already taken by
    rejected: list[tuple[str, str]] = []
    skipped_neutral: list[str] = []

    # Filled in once the import pass has run: the abbreviations actually admitted, so a
    # variation is never allowed to redirect a spelling away from a reporter in its own
    # right. Reporters-db names that were rejected do not reserve anything -- dropping
    # `Pa. C.` is what frees `Pac.` to mean the Pacific Reporter, which is what it means.
    canonical_norms: set[str] = set()

    # Spellings reporters-db records for a reporter the curated table already has, against
    # the reporters-db key that reporter belongs to.
    #
    # Normalising away periods and spaces makes distinct abbreviations collide: `Pa. C.`,
    # the Pennsylvania County Court Reports, folds to the same key as `Pac.`, which is how
    # a great many opinions spell the Pacific Reporter. Importing the first would quietly
    # take every `133 Pac. 303` away from `P.` and give it to a county court. So an import
    # that captures a curated reporter's spelling is dropped -- unless it is another series
    # of that same reporter, where capturing the spelling is the point.
    curated_spelling_owner: dict[str, set[str]] = defaultdict(set)
    for key, entries in rdb.items():
        for e in entries:
            eds = e.get("editions", {}) or {}
            if not any(abbreviation_key(ed) in curated for ed in eds):
                continue
            for var in (e.get("variations") or {}):
                curated_spelling_owner[abbreviation_key(var)].add(key)

    # A variation that reporters-db maps to more than one reporter tells us nothing about
    # which was meant, so it is dropped rather than guessed at.
    #
    # Keyed by the NORMALISED spelling, because that is what recite looks reporters up by.
    # `Pac.` is the Pacific Reporter and `Pa.C.` is Pennsylvania Commonwealth, and both
    # reduce to "pac" — written differently, indistinguishable once recite has folded the
    # periods away. Keying on the spelling as written let both in, and whichever was
    # registered first answered for the other: `Pa.C.` came back as `P.`
    var_targets: dict[str, set[str]] = defaultdict(set)
    for entries in rdb.values():
        for e in entries:
            for var, canon in (e.get("variations") or {}).items():
                for t in (canon if isinstance(canon, list) else [canon]):
                    var_targets[abbreviation_key(var)].add(abbreviation_key(t))

    for key in sorted(rdb):
        for entry in rdb[key]:
            ct = entry.get("cite_type")
            if ct not in CITE_TYPES:
                continue
            if CITE_TYPES[ct] == "SKIP" and not (
                set(entry.get("editions", {})) & NEUTRAL_BUT_PAGINATED
            ):
                skipped_neutral.extend(entry.get("editions", {}))
                continue
            jurisdiction = CITE_TYPES[ct]
            if jurisdiction == "SKIP":
                jurisdiction = "federal"
            editions = entry.get("editions", {}) or {}
            ordered = sorted(editions, key=lambda e: (year_of(editions[e].get("start")) or 0, e))
            for n, ed in enumerate(ordered, start=1):
                span = editions[ed] or {}
                norm = abbreviation_key(ed)
                if norm in curated:
                    claimed[norm] = ed
                    continue
                if norm in claimed:
                    continue
                why = dangerous(ed)
                if why:
                    rejected.append((ed, why))
                    continue
                owners = curated_spelling_owner.get(norm)
                if owners and key not in owners:
                    rejected.append(
                        (ed, f"folds onto a spelling of {'/'.join(sorted(owners))}, which is curated")
                    )
                    continue
                claimed[norm] = ed
                new.append(
                    {
                        "abbrev": ed,
                        "name": entry.get("name") or ed,
                        "family": "flp-" + abbreviation_key(key),
                        "series": n,
                        "start": year_of(span.get("start")) or 1600,
                        "end": year_of(span.get("end")),
                        "jurisdiction": jurisdiction,
                        "cite_type": ct,
                        "volume_is_year": volume_is_a_year(entry),
                    }
                )

    canonical_norms = set(curated) | {abbreviation_key(r["abbrev"]) for r in new}

    # Variations are attached after every canonical name is known, so that one can never
    # shadow a reporter in its own right.
    for key in sorted(rdb):
        for entry in rdb[key]:
            if entry.get("cite_type") not in CITE_TYPES:
                continue
            if CITE_TYPES[entry["cite_type"]] == "SKIP":
                continue
            for var, canon in sorted((entry.get("variations") or {}).items()):
                vnorm = abbreviation_key(var)
                targets = var_targets[vnorm]
                if len(targets) != 1:
                    rejected.append(
                        (var, f"reduces to a key {len(targets)} different reporters claim")
                    )
                    continue
                target = canon if isinstance(canon, str) else canon[0]
                if vnorm in canonical_norms:
                    rejected.append((var, "is itself the canonical name of a reporter"))
                    continue
                if vnorm == abbreviation_key(target):
                    continue        # differs only in punctuation; abbreviation_key already folds it
                why = dangerous(var)
                if why:
                    rejected.append((var, why))
                    continue
                if target in variations and var in variations[target]:
                    continue
                variations[target].append(var)

    # A variation is only useful if the reporter it points at is one recite knows, either
    # from the curated table or from the entries just imported.
    known = set(curated) | {abbreviation_key(r["abbrev"]) for r in new}
    variations = {
        k: sorted(set(v)) for k, v in variations.items() if abbreviation_key(k) in known
    }
    return new, variations, rejected, skipped_neutral


def emit_reporters(new, variations, rdb_version: str) -> str:
    out = [
        "# ---------------------------------------------------------------------------",
        "# Reporters and reporter spellings from the Free Law Project's reporters-db.",
        "#",
        "# GENERATED by tools/flp_import.py. Do not edit; re-run the importer instead.",
        f"# Source: reporters-db {rdb_version}, BSD-2-Clause, (c) Free Law Project.",
        "# See THIRD-PARTY-NOTICES.md.",
        "#",
        "# Every entry here is `curated = false`: reporters-db records which reporters",
        "# exist and how they are spelled, not which classes of court report to them or",
        "# which of two parallel reporters ALWD prefers. The rules that need that metadata",
        "# skip an uncurated entry rather than guess at it, so importing a reporter adds",
        "# recognition without inventing findings. Move an entry into reporters.toml, with",
        "# its Appendix 1 metadata filled in, to bring it under the full rule set.",
        "#",
        "# `[[variation]]` lists spellings that appear in real filings for a reporter one of",
        "# the tables already has. They are matched, and then reported: a writer who typed",
        "# `291 AD2d 298` is told the citation form is `291 A.D.2d 298`.",
        "# ---------------------------------------------------------------------------",
        "",
    ]
    for r in new:
        out.append("[[reporter]]")
        out.append(f"abbrev = {toml_str(r['abbrev'])}")
        out.append(f"name = {toml_str(r['name'])}")
        out.append(f"family = {toml_str(r['family'])}")
        out.append(f"series = {r['series']}")
        out.append(f"start = {r['start']}")
        if r["end"] is not None:
            out.append(f"end = {r['end']}")
        if r["jurisdiction"]:
            out.append(f"jurisdiction = {toml_str(r['jurisdiction'])}")
        out.append('kind = "unofficial"')
        out.append("court_classes = []")
        if r["volume_is_year"]:
            out.append("volume_is_year = true")
        out.append("curated = false")
        out.append("")
    for canon in sorted(variations):
        out.append("[[variation]]")
        out.append(f"of = {toml_str(canon)}")
        out.append(f"spellings = {toml_list(variations[canon])}")
        out.append("")
    return "\n".join(out)


# ---------------------------------------------------------------------------
# courts-db
# ---------------------------------------------------------------------------

# courts-db `level`: colr = court of last resort, iac = intermediate appellate court,
# gjc = general-jurisdiction trial court, ljc = limited-jurisdiction trial court
# (municipal, traffic, juvenile). A limited-jurisdiction court is not cited in a brief,
# and its abbreviations are the ones most likely to collide with ordinary prose, so the
# whole level is left out.
# A trial court is not what a brief cites. Measured against the ten-percent CourtListener
# corpus, importing the general-jurisdiction trial courts as well added 431 entries and
# resolved seven more parentheticals across 6,187 opinions — while more than doubling the
# court alternation the linter compiles at start-up. Their abbreviations are also the ones
# most likely to collide with ordinary prose. A user who cites one adds it with [[courts]].
STATE_LEVEL = {"colr": "state-high", "iac": "state-inter"}

# Bodies courts-db carries that are not courts, or whose abbreviation is a phrase rather
# than a citation form.
NOT_A_COURT = re.compile(
    r"House of Rep|Senate|Legislature|Attorney General|Governor|Commission on",
    re.IGNORECASE,
)

# The two-letter codes recite's own court table uses for `place`. Anything else courts-db
# offers — "us" for a federal court, a stray empty string — names no state.
POSTAL_CODES = {
    "al", "ak", "az", "ar", "ca", "co", "ct", "de", "dc", "fl", "ga", "hi", "id", "il",
    "in", "ia", "ks", "ky", "la", "me", "md", "ma", "mi", "mn", "ms", "mo", "mt", "ne",
    "nv", "nh", "nj", "nm", "ny", "nc", "nd", "oh", "ok", "or", "pa", "ri", "sc", "sd",
    "tn", "tx", "ut", "vt", "va", "wa", "wv", "wi", "wy", "pr", "vi", "gu", "mp", "as",
}

# Abbreviations recite builds itself rather than looks up.
DERIVED_PREFIX = re.compile(r"^(?:Bankr\.|B\.A\.P\.)", re.IGNORECASE)


def court_class(c: dict) -> str | None:
    system, level, typ = c.get("system"), c.get("level"), c.get("type")
    # Bankruptcy courts and bankruptcy appellate panels are recite's own construction: it
    # derives them from the district or circuit under the `Bankr.` / `B.A.P.` prefix, as
    # courts.toml explains. Importing courts-db's explicit `Bankr. S.D.N.Y.` entries would
    # shadow that machinery with a flat entry that has no district behind it, so the whole
    # type is left to recite.
    if typ == "bankruptcy":
        return None
    # An attorney general is not a court, whatever else it issues opinions about.
    if typ == "ag":
        return None
    if system == "federal":
        if c.get("id") == "scotus":
            return "scotus"
        if typ == "appellate":
            return "circuit"
        if typ == "trial":
            return "district"
        return "specialized"
    # courts-db records `jurisdiction` as null on every federal district court and on the
    # Supreme Court, and its `location` for the Ninth Circuit is "California" — deriving a
    # place from that would put a nationwide court in one state and corrupt the authority
    # analysis. `place` is taken from `jurisdiction` alone, and is simply absent where
    # courts-db does not give one.
    if system == "state":
        return STATE_LEVEL.get(level)
    # Tribal and territorial courts have no class of their own in ALWD Appendix 1; they
    # are cited the way the specialised federal courts are.
    if system in ("tribal", "territorial", "colonial", "extraterritorial", "special"):
        return "specialized"
    return None


def build_courts(cdb: list, curated: set[str]):
    new: list[dict] = []
    rejected: list[tuple[str, str]] = []
    seen: set[str] = set()
    for c in sorted(cdb, key=lambda x: x.get("id") or ""):
        cs = (c.get("citation_string") or "").strip()
        name = (c.get("name") or "").strip()
        if not cs or not name:
            continue
        if NOT_A_COURT.search(name):
            rejected.append((cs, "not a court"))
            continue
        if DERIVED_PREFIX.match(cs):
            rejected.append((cs, "recite derives this from the court it prefixes"))
            continue
        klass = court_class(c)
        if klass is None:
            rejected.append((cs, f"no class for system={c.get('system')!r} level={c.get('level')!r}"))
            continue
        norm = abbreviation_key(cs)
        if norm in curated or norm in seen:
            continue
        why = dangerous(cs)
        if why:
            rejected.append((cs, why))
            continue
        seen.add(norm)
        # `place` is the state or territory whose court this is. courts-db gives a federal
        # court the jurisdiction "U.S.", which is not one — and a court placed in a state
        # called "us" is a court the authority analysis would reason about wrongly.
        place = None
        j = (c.get("jurisdiction") or "").replace(".", "").strip().lower()
        if j in POSTAL_CODES:
            place = j
        new.append(
            {
                "abbrev": cs,
                "name": name,
                "class": klass,
                "jurisdiction": "federal" if c.get("system") == "federal" else "state",
                "place": place,
                "id": c.get("id"),
            }
        )
    return new, rejected


def emit_courts(new, cdb_version: str) -> str:
    out = [
        "# ---------------------------------------------------------------------------",
        "# Courts from the Free Law Project's courts-db.",
        "#",
        "# GENERATED by tools/flp_import.py. Do not edit; re-run the importer instead.",
        f"# Source: courts-db {cdb_version}, BSD-2-Clause, (c) Free Law Project.",
        "# See THIRD-PARTY-NOTICES.md.",
        "#",
        "# Every entry is `curated = false`. courts-db records that a court exists and how",
        "# its name is abbreviated; it does not record which circuit it sits in, what",
        "# reviews it, or whether its published decisions bind its own later panels. The",
        "# authority rules, which reason over exactly those facts, treat an uncurated court",
        "# as one whose precedential weight they cannot speak to, rather than guessing.",
        "#",
        "# Limited-jurisdiction trial courts (municipal, traffic, juvenile) are left out:",
        "# they are not cited in a brief, and their abbreviations are the ones most likely",
        "# to collide with ordinary prose.",
        "# ---------------------------------------------------------------------------",
        "",
    ]
    for c in new:
        out.append("[[court]]")
        out.append(f"abbrev = {toml_str(c['abbrev'])}")
        out.append(f"name = {toml_str(c['name'])}")
        out.append(f"class = {toml_str(c['class'])}")
        out.append(f"jurisdiction = {toml_str(c['jurisdiction'])}")
        if c["place"]:
            out.append(f"place = {toml_str(c['place'])}")
        # Most states' intermediate appellate courts bind every trial court in the state,
        # so that is the field's default -- but Texas, Ohio and Louisiana district theirs,
        # and courts-db does not record which kind a court is. Saying "binding" of a court
        # that only binds its own district tells a lawyer an authority is mandatory when it
        # is persuasive, so an uncurated entry claims the narrower reach.
        if c["class"] == "state-inter":
            out.append("inter_binds_statewide = false")
        out.append("curated = false")
        out.append("")
    return "\n".join(out)


# ---------------------------------------------------------------------------


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--reporters-db", required=True, type=Path,
                    help="the reporters_db/data directory holding reporters.json")
    ap.add_argument("--courts-db", required=True, type=Path,
                    help="the courts_db/data directory holding courts.json")
    # Required, not defaulted: the generated files record the version they came from, and
    # a default of "unknown" would let a regeneration silently rewrite that stamp — which
    # the CI job comparing the checked-in tables against a fresh run would then report as
    # a diff nobody could explain.
    ap.add_argument("--reporters-db-version", required=True,
                    help="the reporters-db version being read, recorded in the output")
    ap.add_argument("--courts-db-version", required=True,
                    help="the courts-db version being read, recorded in the output")
    ap.add_argument("--out", type=Path, default=DATA)
    ap.add_argument("--report", type=Path, help="write the rejection report here")
    args = ap.parse_args()

    rdb = json.loads((args.reporters_db / "reporters.json").read_text())
    cdb = json.loads((args.courts_db / "courts.json").read_text())
    cur_reps, cur_courts = load_curated()

    new_reps, variations, rep_rejected, neutral = build_reporters(rdb, cur_reps)
    new_courts, court_rejected = build_courts(cdb, cur_courts)

    (args.out / "reporters_flp.toml").write_text(
        emit_reporters(new_reps, variations, args.reporters_db_version)
    )
    (args.out / "courts_flp.toml").write_text(emit_courts(new_courts, args.courts_db_version))

    n_var = sum(len(v) for v in variations.values())
    print(f"reporters: {len(new_reps)} imported, {n_var} variation spellings "
          f"for {len(variations)} reporters, {len(rep_rejected)} rejected")
    print(f"courts:    {len(new_courts)} imported, {len(court_rejected)} rejected")
    print(f"neutral citation formats skipped (handled by the neutral pattern): {len(set(neutral))}")

    if args.report:
        args.report.write_text(json.dumps({
            "reporters_imported": [r["abbrev"] for r in new_reps],
            "reporters_rejected": rep_rejected,
            "variations": variations,
            "courts_imported": [c["abbrev"] for c in new_courts],
            "courts_rejected": court_rejected,
            "neutral_skipped": sorted(set(neutral)),
        }, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
