# How recite is written

recite follows the [Google Rust style guide](https://google.github.io/styleguide/rustguide.html),
which in turn defers to the [Rust style guide](https://doc.rust-lang.org/nightly/style-guide/)
and the [Rust API guidelines](https://rust-lang.github.io/api-guidelines/) wherever it says
nothing of its own. This file says how: which of its rules a tool holds, which ones review
holds, and where this codebase takes one of the exceptions the guide itself offers. The
rules marked `[chrome]` or `[Fuchsia]` in the guide are for those codebases and are not
applied here.

The guide's own goals decide the close calls: readability over writeability, consistency
with the wider Rust ecosystem, and a rule that does not pull its weight is not a rule.

## What the tools hold

### rustfmt

Formatting is rustfmt's, at its defaults (100 columns), and nothing opts out of it: there
is no `#[rustfmt::skip]`, which the guide allows only for hand-aligned or generated code.

The guide asks for three options that only nightly rustfmt has. Stable rustfmt leaves
alone what they do, so formatting is two passes — `make fmt` runs both — and `make check`
and CI's `checks` job check both:

| Option | Rule |
|---|---|
| `imports_granularity = "Module"` | A `use` statement imports items from one module |
| `hex_literal_case = "Lower"` | Lower-case hex literals: `0xa0`, not `0xA0` |
| `format_macro_matchers = true` | Macro matchers are formatted too |

The nightly is pinned (`RUSTFMT_NIGHTLY` in the Makefile, and the `checks` job in
`.github/workflows/ci.yml`; move them together), so that a new nightly cannot fail a
change that changed nothing. Install it once with

```bash
rustup toolchain install nightly-2026-11-04 --profile minimal --component rustfmt
```

An invisible character in a literal is written as its escape (`'\u{a0}'`), never as
itself.

### Lints

`[workspace.lints]` in the root `Cargo.toml` turns these on for every crate, and CI runs
clippy with `-D warnings`, so each one is an error there. `clippy.toml` sets the two
options they need.

| Lint | Rule |
|---|---|
| `unsafe_code = "forbid"` | No unsafe code unless nothing safe will do. There is none. |
| `missing_docs` | Public APIs are documented |
| `clippy::missing_errors_doc`, `clippy::missing_panics_doc` | A `Result` says when it is an error; a function that can panic says when |
| `clippy::must_use_candidate`, `clippy::return_self_not_must_use` | `#[must_use]` on pure functions and on builder methods |
| `clippy::unwrap_used`, with `allow-unwrap-in-tests` | `expect` with a reason, not `unwrap`; a test may panic as its assertion |
| `clippy::allow_attributes`, `clippy::allow_attributes_without_reason` | An exemption is `#[expect(lint, reason = "…")]`: it says why, and it fails once the lint no longer fires. `allow_attributes` does not look at an inner `#![allow(…)]`, in any module, so `tools/check-boundary.sh` pins the files that may carry one. An inner allow, with a reason, is for the one case `expect` cannot serve — a lint that fires in some compilations of a file and not others — and `tests/common/mod.rs`, across test binaries, is the only one |
| `clippy::missing_assert_message` | An assertion outside a test says why it should hold |
| `clippy::wildcard_imports` | No glob imports |
| `clippy::absolute_paths`, at its default of two segments | Types imported and named unqualified; functions called as `module::function()` |
| `clippy::format_push_string` | `write!`, not `push_str(&format!(..))` |
| `clippy::needless_for_each` | A `for` loop rather than `for_each` |
| `clippy::ref_option` | `Option<&T>`, not `&Option<T>` |
| `clippy::fn_params_excessive_bools` | An enum rather than a run of `bool` parameters |
| `clippy::undocumented_unsafe_blocks` | A `SAFETY:` comment on any unsafe block, should one ever be allowed |

Clippy's default set already covers several more: `ptr_arg` and `borrowed_box` (accept
`&[T]`, `&str` and `&T`), `should_implement_trait`, `new_without_default`,
`len_without_is_empty`, `wrong_self_convention`, `unnecessary_unwrap` and
`derivable_impls`.

## What review holds

No lint can check these, so they are written down here and applied by whoever reviews a
change.

- **Modules.** A module with submodules holds only `mod` declarations and re-exports, so
  every `mod.rs` and crate root is a map. The exceptions are the few lines of
  tie-together code the guide allows: `rules::run_all`, which calls each rule family;
  each binary's `main`; and the browser modules' start hook, with `recite-wasm`'s
  one-line conversion of an error into the `JsError` the page receives. A leaf module is named after
  its primary item — `block.rs` holds `Block`, `table_of_authorities.rs` holds
  `TableOfAuthorities` — which is why `config::config` and `scanner::scanner` carry an
  `#[expect(clippy::module_inception)]`.
- **Imports.** One `use` per module, in four groups: `std`, external crates, the
  workspace's own crates, then `crate` and `super`. A trait imported only for its
  methods is imported inside the function that calls them, unless the file calls them
  throughout (`io::Write` in `report.rs`).
- **Names in code.** A type is imported and named unqualified. A name that is ambiguous by
  nature keeps its module: `io::Result`, `fmt::Result`, `atomic::Ordering`,
  `serde_json::Value`, `ureq::Agent`, and any name that means two things in one file. A
  top-level function is called through its module, `normalise::abbreviation_key(..)` or
  `mem::take(..)`, never imported bare — except that a test module may call the
  functions of the module it tests unqualified, in the spirit of its `use super::*`.
- **Lifetimes.** A lifetime on a type says what it borrows: `RuleContext<'run>`,
  `Scanner<'engine>`, `Session<'host>`, `Reports<'out>`. A single `'a` relating a
  function's output to one of its inputs is fine.
- **Tuples.** Named fields once a tuple crosses a function boundary (`Paren`,
  `ListingName`, the CLI's `Linted`); a tuple destructured where it is made is fine.
- **Checks.** A slice pattern rather than a length check followed by indexing, and
  `let … else` rather than a check followed by `unwrap`, so the compiler proves the
  access.
- **Iterators.** No combinator chain in a `for` loop's header: name it first.
- **Arguments.** A `bool` passed as a bare literal whose meaning the call does not show
  gets a comment: `Request::download(backend, url, /* bearer= */ true)`.
- **Strings.** `format!` rather than `+` for three or more pieces.
- **Abbreviations.** None that a reader outside the project would have to guess:
  `abbreviation_key`, not `norm_abbrev`; `percent_encode`, not `pct`. The ones in common
  use (`io`, `fs`, `num`, `id`, `js`) stay.
- **Mutexes.** A poisoned lock is never read through. The CLI's pipeline `expect`s an
  unpoisoned lock and says why it cannot be poisoned.
- **Std traits.** Where a method does what a standard trait does, the trait is
  implemented too: `Config` is `FromStr` as well as `Config::parse_str`.

## Where an exception is taken

Each of these is one the guide itself offers, and each is a judgement that can be
revisited.

- **`#[non_exhaustive]` is not applied.** The guide asks for it on enums and on structs
  with public fields that are "used by other teams". Every consumer of these crates is in
  this workspace and changes in the same commit, which is the guide's own exception for a
  type whose breakages its owner is committed to fixing, and an exhaustive `match` in an
  adapter is how a new variant gets noticed. Revisit if `recite-core` gains users
  outside the repository.
- **`Arc<Tables>` and `Arc<Patterns>`.** The built-in tables and their compiled patterns
  are built once per process and shared by every `Linter`; a configuration that adds
  reporters gets its own. Unique ownership would mean rebuilding them, which is the 19 ms
  that `docs/ARCHITECTURE.md` describes removing. Functions that only read them take
  `&Tables`.
- **`dyn Trait`.** `lookup::CitationSource`, `lookup::Clock` and the reports'
  `&mut dyn Write` are ports, and the core is compiled into a WebAssembly module with a
  size budget: the guide's code-size exception.
- **`impl Into<String>`.** `Finding::new`, `Finding::suggest` and `Finding::note` are
  called from over two hundred places in the rules, with literals and with formatted
  strings alike, and `recite_connect::Answer::ok` by both hosts and the tests: library
  APIs where call-site ergonomics are the point. Application code (`recite-cli`) takes a
  `String`.
- **Returning `Vec`.** The functions that return one build it as they go and hand it to
  callers that sort, index or serialise it: the guide's listed exceptions.
- **Constructor names.** `new` where there is one obvious way to make a value. Where a
  bare `new` would hide what its argument means, the constructor says it:
  `Host::in_year(2026)`, `Tables::builtin(System::Us)`, `Reports::begin(out, format)`.
- **Macros.** Two, both `macro_rules!`. `regex!` compiles a pattern once per call site,
  which a function cannot do without a `static` at every caller. `rule_ids!` declares
  each rule id and the list of all of them from one table, so the two cannot drift; the
  ids' documentation is written inline, as `///`, where it can be read.
- **Tests.** `#[test]` is this codebase's test framework. A test may `unwrap`, and an
  `assert_eq!` in a test already prints both sides.

## Checking it

```bash
make fmt       # format, both passes
make check     # rustfmt (both), the docs' links, clippy with the lints above, rustdoc,
               # the browser target, the boundary guard and the fuzz targets compiling
```
