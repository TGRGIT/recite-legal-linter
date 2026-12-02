# Third-party notices

recite is distributed under the terms of either the MIT licence or the Apache
Licence 2.0, at your option. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).

Two of its reference tables are generated from data published by the Free Law
Project, and are redistributed here under the terms below; the sections before them say
where recite's other tables, and its benchmark, come from. The generated files are
`crates/recite-core/src/data/reporters_flp.toml` and `crates/recite-core/src/data/courts_flp.toml`; they are compiled into
the `recite` binary, so the notices travel with it. `recite --licenses` prints this
file.

The generator is [`tools/flp_import.py`](tools/flp_import.py), which records the
version of each source package it read.

---

## Citation manuals

recite checks citations against four citation manuals. It is not affiliated with,
sponsored by or endorsed by any of their authors or publishers.

**The ALWD Guide and the McGill Guide.** recite's own reference tables were compiled
with reference to the *ALWD Guide to Legal Citation* (8th ed.), by the Association of
Legal Writing Directors and Coleen M. Barger, and the *Canadian Guide to Uniform Legal
Citation* (the McGill Guide, 9th ed.), by the McGill Law Journal. Those tables are
`crates/recite-core/src/data/reporters.toml`, `courts.toml`, `codes.toml` and
`case_words.toml`, and their Canadian counterparts `reporters_ca.toml`, `courts_ca.toml`
and `case_words_ca.toml`. What they record — the names of courts and reporters, their
abbreviations, the years a series covers, the abbreviations of words in a case name —
are facts about the sources cited, and the tables arrange them for recite's own rules.
`docs/rules/` and recite's messages explain each rule in recite's own words and cite the
manual's rule number, quoting no more of either manual than the few words a point turns
on. The manuals remain the authority for their rules: read the rule itself in your copy
before relying on a finding.

**The Bluebook.** "The Bluebook" is a registered trademark of the Harvard Law Review
Association. recite uses the name only to identify the citation style that its
`bluebook` schema checks against, and the rule numbers it gives for that schema were not
taken from the Bluebook itself.

**The Indigo Book.** *The Indigo Book: A Manual of Legal Citation* (2d ed.), by
Christopher Jon Sprigman and the students who worked with him, is dedicated to the
public domain under the Creative Commons CC0 1.0 Universal dedication. recite's
documentation quotes it, and `crates/recite-core/tests/data/indigo.toml` carries
citations from it. recite thanks its authors for making it free to read and to reuse.

---

## The benchmark corpus

The benchmark under `bench/eyecite/` is built only from documents that are in the public
domain in the United States: the opinions of courts, in which no one holds copyright
under the government edicts doctrine, and works of the United States government —
Federal Register documents, the briefs the United States files, Congressional Research
Service reports and the opinions of the Office of Legal Counsel — which 17 U.S.C. § 105
excludes from copyright protection. The corpus manifest records each document's genre,
which is the basis on which it is public, and where it came from: an opinion's court and
CourtListener cluster, a Federal Register document's issue, a brief's docket and URL, a
report's or an OLC opinion's URL.

---

## reporters-db

<https://github.com/freelawproject/reporters-db>

Source of `crates/recite-core/src/data/reporters_flp.toml`: the reporter abbreviations recite's own
reporter table does not carry, and the variant spellings of reporters it does.

```
Copyright (c) 2014, Free Law Project
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

* Redistributions of source code must retain the above copyright notice, this
  list of conditions and the following disclaimer.

* Redistributions in binary form must reproduce the above copyright notice,
  this list of conditions and the following disclaimer in the documentation
  and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```

---

## courts-db

<https://github.com/freelawproject/courts-db>

Source of `crates/recite-core/src/data/courts_flp.toml`: the courts recite's own court table does
not carry.

```
BSD 2-Clause License

Copyright (c) 2020, Free Law Project
All rights reserved.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
