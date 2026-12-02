#!/usr/bin/env python3
"""Every link between the repository's own documents resolves.

The docs cross-reference each other by path and by heading -- `docs/CI.md`,
`README.md#configuration`, `[the table](#what-binds-what)` -- and a renamed file or a
reworded heading breaks them without anything going red. This reads every Markdown file
git tracks and checks each link that stays inside the repository:

  * a relative path, or one from the repository's root, names a file or directory that
    exists, spelt with the same case, so a macOS checkout fails what Linux would;
  * a `#fragment` on a Markdown file, or on its own, names a heading in that file by the
    anchor GitHub gives it, numbered as GitHub numbers a repeated one, or an element's
    explicit `id`, or an `<a name>`.

Inline links and images with any form of title, and reference definitions, are read;
percent-escapes are decoded and a `?query` is dropped, as a browser would. Links out of
the repository (`https:`, `mailto:`) are not fetched: whether a website is up is not a
property of this commit. Links inside code spans, fenced blocks and HTML comments, and
escaped brackets, are not links. A fragment on a file that is not Markdown
(`ci.yml#L40`) is not checked.

What it does not model, because no document here uses it: indented code blocks, and
headings or fences inside a list item or a blockquote.

Like tools/check-boundary.sh, it proves itself before it is believed: documents holding
an example of each of the above, with links it must accept and links it must refuse, are
checked first, and the run fails if the checker gets any of them wrong.

    tools/check-links.py            # check the repository; exit 1 on a broken link

Run by `make check` and by CI's `checks` job.
"""

import html
import os
import re
import subprocess
import sys
import tempfile
import unicodedata
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parent.parent

# An inline link or image, `[text](target)`, the target bare or in angle brackets and
# followed by a title in any of its three quotings. The text may hold one level of
# brackets, as `[`[x]`](y)` does.
TITLE = r"""(?:\s+(?:"[^"]*"|'[^']*'|\([^)]*\)))?"""
INLINE = re.compile(
    r"!?\[(?:[^\[\]]|\[[^\]]*\])*\]\(\s*(?:<([^>]*)>|([^)\s]*))" + TITLE + r"\s*\)"
)
# A reference definition, `[label]: target "title"`, and not a footnote, `[^1]: text`.
REFERENCE = re.compile(r"^\s{0,3}\[(?!\^)[^\]]+\]:\s*(?:<([^>]*)>|(\S+))" + TITLE + r"\s*$")
ATX = re.compile(r"^\s{0,3}(#{1,6})(?:\s+(.*?))?(?:\s+#+)?\s*$")
SETEXT = re.compile(r"^\s{0,3}(=+|-+)\s*$")
# An explicit anchor: any element's `id`, or an `<a>`'s `name`. The space before the
# attribute keeps `data-id` and `data-name` out.
HTML_ANCHOR = re.compile(
    r"""<[a-zA-Z][\w-]*\s(?:[^>]*\s)?id\s*=\s*["']([^"']+)["']"""
    r"""|<a\s(?:[^>]*\s)?name\s*=\s*["']([^"']+)["']""",
    re.I,
)
FENCE = re.compile(r"^\s{0,3}(`{3,}|~{3,})(.*)$")
CODE_SPAN = re.compile(r"(`+)(.+?)\1")
EXTERNAL = re.compile(r"^[a-zA-Z][a-zA-Z0-9+.-]*:")


def prose_lines(text):
    """The lines of a Markdown document outside fenced code and HTML comments: each as
    written, and with its code spans, comments and escaped brackets blanked, which is
    where a link can be."""
    fence = None
    comment = False
    for number, line in enumerate(text.splitlines(), 1):
        m = FENCE.match(line)
        if fence:
            # A closing fence is as long as the opening one or longer, and says nothing
            # after it.
            if m and m.group(1)[0] == fence[0] and len(m.group(1)) >= len(fence) \
                    and not m.group(2).strip():
                fence = None
            continue
        if m and not comment:
            fence = m.group(1)
            continue
        blank = CODE_SPAN.sub(lambda c: " " * len(c.group(0)), line)
        blank = blank.replace("\\[", "  ").replace("\\]", "  ")
        out = []
        i = 0
        while i < len(blank):
            if comment:
                end = blank.find("-->", i)
                if end < 0:
                    out.append(" " * (len(blank) - i))
                    i = len(blank)
                else:
                    out.append(" " * (end + 3 - i))
                    i = end + 3
                    comment = False
            else:
                start = blank.find("<!--", i)
                if start < 0:
                    out.append(blank[i:])
                    i = len(blank)
                else:
                    out.append(blank[i:start])
                    i = start
                    comment = True
        yield number, line, "".join(out)


def heading_text(raw):
    """A heading's text as GitHub renders it: code spans kept, links, images, HTML and
    emphasis not, and entities decoded."""
    text = CODE_SPAN.sub(lambda c: c.group(2), raw)
    text = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"<[^>]+>", "", text)
    text = text.replace("**", "").replace("*", "")
    # `_` is emphasis only at a word's edge: `_why_` loses it, `snake_case` keeps it.
    text = re.sub(r"(?<!\w)(__?)(?=\S)(.+?)(?<=\S)\1(?!\w)", r"\2", text)
    return html.unescape(text)


def slug(text):
    """The anchor GitHub gives a heading: lower case, punctuation dropped, spaces to
    hyphens. Letters, digits, `_` and `-` survive, in any script."""
    out = []
    for ch in text.strip().lower():
        if ch in " -_" or ch.isalnum() or unicodedata.category(ch).startswith("M"):
            out.append("-" if ch == " " else ch)
    return "".join(out)


def anchors(text):
    """Every fragment a document answers to: its headings, ATX and setext, numbered as
    github-slugger numbers a repeated one, and its explicit HTML anchors."""
    found = set()
    occurrences = {}

    def add(heading):
        base = slug(heading_text(heading))
        result = base
        # github-slugger: a repeat takes the next free `-N`, and that N is counted
        # against the original, so `Foo`, `Foo`, `Foo 1` give foo, foo-1, foo-1-1.
        while result in occurrences:
            occurrences[base] += 1
            result = f"{base}-{occurrences[base]}"
        occurrences[result] = 0
        found.add(result)

    previous = None
    for _, line, prose in prose_lines(text):
        atx = ATX.match(line)
        setext = SETEXT.match(line)
        if atx:
            add(atx.group(2) or "")
            previous = None
        elif setext and previous is not None:
            add(previous)
            previous = None
        else:
            # Only a paragraph's line can be underlined into a heading.
            stripped = line.strip()
            plain = stripped and not re.match(r"([-*+>|]|\d+[.)])(\s|$)", stripped)
            previous = line if plain and previous is None else (None if not stripped else "")
            if previous == "":
                previous = None
        for a, b in HTML_ANCHOR.findall(prose):
            found.add(a or b)
    return found


def targets(text):
    for number, _, line in prose_lines(text):
        for m in INLINE.finditer(line):
            yield number, m.group(1) if m.group(1) is not None else m.group(2)
        m = REFERENCE.match(line)
        if m:
            yield number, m.group(1) if m.group(1) is not None else m.group(2)


def exists_as_spelt(path, root):
    """Whether `path` exists with every component spelt as it is, which a
    case-insensitive file system would otherwise forgive."""
    if not path.exists():
        return False
    current = root
    for part in path.relative_to(root).parts:
        try:
            if part not in os.listdir(current):
                return False
        except OSError:
            return False
        current = current / part
    return True


def read(path):
    """A document's text, or why it could not be read."""
    try:
        return path.read_text(encoding="utf-8-sig"), None
    except (OSError, UnicodeDecodeError) as e:
        return None, f"cannot be read: {e.__class__.__name__}: {e}"


def check(root, files):
    """Every broken link in `files` (paths relative to `root`), as messages."""
    root = root.resolve()
    broken = []
    cache = {}

    def anchors_of(path):
        if path not in cache:
            text, _ = read(path)
            cache[path] = anchors(text) if text is not None else set()
        return cache[path]

    for rel in files:
        doc = root / rel
        text, why = read(doc)
        if text is None:
            broken.append(f"{rel}: {why}")
            continue
        for number, target in targets(text):
            if not target or EXTERNAL.match(target) or target.startswith("//"):
                continue
            path, _, fragment = target.partition("#")
            path = unquote(path.partition("?")[0])
            fragment = unquote(fragment)
            if not path:
                base = doc
            elif path.startswith("/"):
                base = root / path.lstrip("/")
            else:
                base = doc.parent / path
            dest = Path(os.path.normpath(base))
            where = f"{rel}:{number}: {target}"
            try:
                dest.relative_to(root)
            except ValueError:
                broken.append(f"{where}: leaves the repository")
                continue
            if not exists_as_spelt(dest, root):
                broken.append(f"{where}: no such file")
                continue
            if fragment and dest.suffix == ".md" and fragment not in anchors_of(dest):
                broken.append(f"{where}: no heading or anchor #{fragment}")
    return broken


def self_test():
    """The checker, against documents whose answers are known. Returns the failures."""
    accept = [
        # Headings, by the anchor GitHub gives them.
        ("# Title", "#title"),
        ("## Where the key may be sent", "#where-the-key-may-be-sent"),
        ("## `.docx`", "#docx"),
        ("### What binds — what?", "#what-binds--what"),
        ("## Closed ##", "#closed"),
        ("## The [table](b/c.md) and <em>this</em>", "#the-table-and-this"),
        ("## **Bold** and _why_ not snake_case", "#bold-and-why-not-snake_case"),
        ("## Q&amp;A", "#qa"),
        ("## Café", "#café"),
        ("Underlined\n==========", "#underlined"),
        ("Second level\n---", "#second-level"),
        # Explicit anchors.
        ('<a id="custom"></a>', "#custom"),
        ('<a name="named"></a>', "#named"),
        ('<h3 id="on-a-heading">x</h3>', "#on-a-heading"),
    ]
    refuse = [
        ("# Title", "#nowhere"),
        ('<p data-id="no">x</p>', "#no"),
        ("```html\n<a id=\"fenced\"></a>\n```", "#fenced"),
        ("<!-- <a id=\"hidden\"></a> -->", "#hidden"),
    ]
    lines = []
    for i, (body, frag) in enumerate(accept):
        lines += body.split("\n") + ["", f"[ok {i}]({frag})", ""]
    lines += [
        "## Twice", "## Twice", "## Twice 1",
        "[ok dupe](#twice-1) [ok dupe dupe](#twice-1-1)",
        "## Thrice", "## Thrice 1", "## Thrice",
        "[ok skips a taken number](#thrice-2)",
        "[ok file](b/c.md) [ok dir](b) [ok up](b/../a.md) [ok root](/b/c.md)",
        "[ok other](b/c.md#section-one) [ok query](b/c.md?plain=1#section-one)",
        "[ok spaces](b/two%20words.md) [ok angle](<b/two words.md>)",
        '[ok titled](b/c.md "T") [ok single](b/c.md \'T\') [ok paren](b/c.md (T))',
        "![ok image](b/c.md) [ok ext](https://example.com/x#y) [ok mail](mailto:a@b.c)",
        "[ok protocol-relative](//example.com/x)",
        "[ok non-md fragment](b/c.yml#L3) [^1] and \\[not](missing.md) a link",
        "`[not a link](missing.md)` <!-- [nor](missing.md) -->",
        "<!--",
        "[nor this](missing.md)",
        "-->",
        "~~~",
        "[not a link either](missing.md)",
        "~~~",
        "```",
        "``` this has words after it, so it closes nothing",
        "[still code](missing.md)",
        "```",
        "````",
        "```",
        "[a shorter fence closes nothing either](missing.md)",
        "````",
        "[ref]: b/c.md#section-one 'title'",
        "[^1]: missing.md",
        "",
    ]
    bad_start = len(lines) + 1
    for _, frag in refuse:
        lines += [f"[BAD]({frag})"]
    lines += [
        "[BAD file](missing.md) [BAD case](B/c.md) [BAD out](../outside.md)",
        "[BAD titled](missing.md 'T') [BAD angle](<missing file.md>)",
        "[BAD other](b/c.md#section-two) [BAD dupe](#twice-3)",
        "[BAD ref]: b/c.md#nope",
        "[BAD titled ref]: b/c.md#nope2 \"title\"",
    ]
    for body, _ in refuse[1:]:
        lines += ["", body]
    n = bad_start
    want = {
        f"a.md:{n}: #nowhere: no heading or anchor #nowhere",
        f"a.md:{n + 1}: #no: no heading or anchor #no",
        f"a.md:{n + 2}: #fenced: no heading or anchor #fenced",
        f"a.md:{n + 3}: #hidden: no heading or anchor #hidden",
        f"a.md:{n + 4}: missing.md: no such file",
        f"a.md:{n + 4}: B/c.md: no such file",
        f"a.md:{n + 4}: ../outside.md: leaves the repository",
        f"a.md:{n + 5}: missing.md: no such file",
        f"a.md:{n + 5}: missing file.md: no such file",
        f"a.md:{n + 6}: b/c.md#section-two: no heading or anchor #section-two",
        f"a.md:{n + 6}: #twice-3: no heading or anchor #twice-3",
        f"a.md:{n + 7}: b/c.md#nope: no heading or anchor #nope",
        f"a.md:{n + 8}: b/c.md#nope2: no heading or anchor #nope2",
        "bad.md: cannot be read",
    }
    docs = {
        "a.md": "﻿" + "\n".join(lines),
        "b/c.md": "# Section one\n",
        "b/two words.md": "x\n",
        "b/c.yml": "x: 1\n",
    }
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp) / "repo"
        for name, body in docs.items():
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            (root / name).write_text(body, encoding="utf-8")
        (root / "bad.md").write_bytes(b"# \xff not UTF-8\n")
        (root.parent / "outside.md").write_text("# Outside\n", encoding="utf-8")
        got = {g.split(": UnicodeDecodeError")[0] for g in check(root, ["a.md", "bad.md"])}
    problems = [f"missed: {w}" for w in sorted(want - got)]
    problems += [f"wrongly reported: {g}" for g in sorted(got - want)]
    return problems


def main():
    problems = self_test()
    if problems:
        print("tools/check-links.py no longer checks what it claims to:", file=sys.stderr)
        for p in problems:
            print(f"  {p}", file=sys.stderr)
        return 1

    files = subprocess.run(
        ["git", "ls-files", "-z", "--", "*.md"],
        cwd=ROOT, check=True, capture_output=True,
    ).stdout.decode().split("\0")
    files = [f for f in files if f]
    broken = check(ROOT, files)
    if broken:
        print("links that do not resolve:", file=sys.stderr)
        for b in broken:
            print(f"  {b}", file=sys.stderr)
        return 1
    print(f"links: ok ({len(files)} documents)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
