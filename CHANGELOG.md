# Changelog

What each release of recite changed, newest first. The version is the workspace's, in
`Cargo.toml`, and a release is the tag `v` and that number, made from `main` when a
commit there carries a version with no release. A release's notes on GitHub are its
section here.

## [Unreleased]

- **The site refuses to deploy without its linter.** `wrangler deploy` in `web/` now
  stops when the WebAssembly modules have not been built, instead of publishing a page
  whose linter answers 404, and `wrangler dev` says so as it starts. Where it has
  happened anyway, the page says the linter could not be loaded rather than "unknown
  error".

## [0.1.0] - 2026-12-08

The first public release.

- **The linter.** Rules over cases, statutes and regulations, short forms, signals,
  quotations and typeface. Each finding names the rule it comes from in the manual chosen
  with `--schema`: the ALWD Guide (8th ed.), the Bluebook (21st ed.), the Indigo Book (2d
  ed.) or the McGill Guide (9th ed.). Errors are citations that cannot be right as
  written; warnings are departures from convention. Every severity is configurable in
  `recite.toml`.
- **What it reads.** `.docx` directly, with footnotes in reference order, character
  formatting and tracked changes; Markdown; plain text.
- **What it writes.** Findings for a terminal, as JSON, or as GitHub annotations; the
  table of authorities (`--table-of-authorities`); every citation and what each short
  form refers to (`--citations`).
- **Authority.** With `[authority] court` set, which cited decisions bind that court and
  which only persuade it.
- **Verification, opt-in.** With `COURT_LISTENER_API_KEY` set, each full case citation is
  looked up in CourtListener.
- **Documents where they live, opt-in.** Google Drive, OneDrive and SharePoint links as
  inputs, each source behind its own switch.
- **In the browser.** The same linter compiled to WebAssembly, in `web/`, which also
  reads PDFs; the document does not leave the tab.
- **Getting it.** Binaries for Linux, macOS and Windows attached to the release, with
  `SHA256SUMS`; `cargo install --git`; and a GitHub Action at the root of the repository.
- **The benchmark.** `bench/eyecite`: recite's citation extraction against eyecite, on
  302,018 public-domain documents and a 20,874-item gold standard.

[Unreleased]: https://github.com/TGRGIT/recite-legal-linter/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/TGRGIT/recite-legal-linter/releases/tag/v0.1.0
