# recite — build, test, install.
#
#   make            same as `make build`
#   make build      release binary at target/release/recite
#   make test       full suite, release mode (the performance guards only run in release)
#   make coverage   the suite instrumented, each crate against its coverage floor
#                   (needs cargo-llvm-cov and the llvm-tools-preview component)
#   make fmt        rustfmt, with the style guide's nightly options (see docs/STYLE.md)
#   make check      rustfmt, the docs' links, clippy, rustdoc, the browser target, the
#                   boundary guard and the fuzz targets compiling
#   make deny       advisories, licences and the dependency graph (needs cargo-deny)
#   make vet        every third-party crate audited or exempted (needs cargo-vet)
#   make locks      every Cargo.lock brought up to the manifests, nothing upgraded: after a
#                   change to a root crate's manifest, which the nested workspaces lock too
#   make scripts    shellcheck over the shell scripts (needs shellcheck)
#   make wasm       build the browser modules into web/public/pkg
#   make web        run the site locally (needs `npm ci` in web/ once)
#   make size       build the browser modules and weigh them against their budgets
#   make imports    build the browser modules and pin what they import from the page
#   make smoke      build the linter for wasm and actually run it
#   make perf       build the browser modules and time the linter in headless Chromium
#   make bench      criterion benchmarks
#   make bench-compare  the benchmarks against a saved `base` baseline; see docs/CI.md
#   make fuzz       every fuzz target, FUZZ_TIME seconds each (needs nightly and cargo-fuzz)
#   make fuzz-list  the fuzz targets and what each one reads; see docs/FUZZING.md
#   make import     regenerate the Free Law Project tables (needs REPORTERS_DB, COURTS_DB)
#   make install    binary, example config and licences to $(PREFIX)
#   make uninstall  remove what install put there
#
# Override the destination with PREFIX (default /usr/local) or, for packaging,
# DESTDIR:   make install PREFIX=$$HOME/.local
#            make install DESTDIR=/tmp/stage PREFIX=/usr

CARGO   ?= cargo
PREFIX  ?= /usr/local
BINDIR  ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share/recite
INSTALL ?= install

BIN     := recite
TARGET  := target/release/$(BIN)

LICENSES := LICENSE-MIT LICENSE-APACHE THIRD-PARTY-NOTICES.md

# The `data` directories of the reporters-db and courts-db distributions.
REPORTERS_DB ?=
COURTS_DB    ?=


# Fails, saying what to run, when the lockfile of the workspace in directory $(1) does not
# match the manifests it locks. cargo's own advice when --locked refuses, to drop the
# flag, is the wrong one here; see `locks` below.
lock_current = @$(CARGO) metadata --manifest-path $(1)/Cargo.toml --format-version 1 --locked >/dev/null || \
  { echo '$(1)/Cargo.lock does not match the manifests it locks: run `make locks`'; exit 1; }

.PHONY: all build test test-quick coverage fmt check deny vet locks scripts wasm web size imports smoke perf bench bench-compare fuzz fuzz-list fuzz-build fuzz-seed fuzz-cmin clean import install uninstall help

all: build

build:
	$(CARGO) build --release -p recite-cli

# Release mode so that the performance guards are not skipped.
test:
	$(CARGO) test --release --workspace

# Debug build, everything except the performance guards; faster to compile.
test-quick:
	$(CARGO) test --workspace

# What CI's `test` job measures: the suite in a debug build, instrumented, then each crate
# against tools/coverage-floors.toml. `python3 tools/coverage.py raise target/coverage.json`
# moves the floors a change has earned. Install once with
#   cargo install cargo-llvm-cov && rustup component add llvm-tools-preview
coverage:
	$(CARGO) llvm-cov --workspace --locked --no-fail-fast \
	  --json --summary-only --output-path target/coverage.json
	python3 tools/coverage.py check target/coverage.json

# The Google Rust style guide asks for three rustfmt options that stable rustfmt does not
# have, so formatting is two passes: a dated nightly with those three, then stable, which
# CI checks too and which leaves what the first pass did alone. The nightly is pinned in
# .github/workflows/ci.yml as well; move the two together. Install it once with
#   rustup toolchain install $(RUSTFMT_NIGHTLY) --profile minimal --component rustfmt
RUSTFMT_NIGHTLY ?= nightly-2026-11-04
RUSTFMT_GUIDE   := imports_granularity=Module,hex_literal_case=Lower,format_macro_matchers=true

fmt:
	$(CARGO) +$(RUSTFMT_NIGHTLY) fmt --all -- --config $(RUSTFMT_GUIDE)
	$(CARGO) fmt --all

# The same checks CI's `checks` job and the start of its `browser` job run, and the
# browser target and the boundary guard are the ones an agent will not think to run.
# The last line compiles the fuzz targets without running them, which stable can do.
#
# The browser target is where this project has actually broken: a dependency that does
# not build for it, and a call that does build for it and then panics. The first is
# caught by the clippy run below; the second cannot be caught by any compiler, which is
# what clippy.toml and tools/check-boundary.sh are for.
#
# rustdoc in two invocations, because the `recite` library and the `recite` binary
# would otherwise collide on target/doc/recite.
check:
	$(CARGO) fmt --all -- --check
	$(CARGO) +$(RUSTFMT_NIGHTLY) fmt --all -- --check --config $(RUSTFMT_GUIDE)
	python3 tools/check-links.py
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --workspace --no-deps --lib --locked
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc -p recite-cli --no-deps --bins --locked
	$(CARGO) clippy -p recite-core -p recite-connect -p recite-wasm -p recite-pdf -p recite-reading \
	  --target wasm32-unknown-unknown --lib --locked -- -D warnings
	./tools/check-boundary.sh
	$(call lock_current,fuzz)
	$(CARGO) check --manifest-path fuzz/Cargo.toml --bins --locked

# deny.toml: RustSec advisories, the licence allow-list, crates.io as the only source,
# and the boundary as the resolved dependency graph sees it.
deny:
	$(CARGO) deny --locked check

# supply-chain/: every third-party crate in Cargo.lock audited, by an imported audit set or
# here, or exempted by name and version, checked offline as CI checks it. Plain `cargo vet`
# also fetches the imported sets' newest audits, which may cover a crate an exemption
# holds (`cargo vet prune` then drops it). See docs/CI.md.
vet:
	$(CARGO) vet --locked --frozen

# fuzz/ is a workspace of its own whose lockfile holds the root's crates it reaches by
# path, each with its version and its list of dependencies: five crates in
# fuzz/Cargo.lock. Every cargo command here and in CI is --locked, so a change to one of
# those manifests — a version bump, a dependency added or moved — is a change to that
# lockfile as well as the root's, in the same diff. `cargo update --workspace` makes it:
# it re-reads the manifests and moves what they moved, and upgrades nothing else. A
# crate new to the root's lockfile then fails `make vet` until it is audited or
# exempted; fuzz/ has no supply-chain/.
locks:
	$(CARGO) update --workspace
	$(CARGO) update --workspace --manifest-path fuzz/Cargo.toml
	@echo 'Then `make vet`. Where it fails: `cargo vet`, then `cargo vet regenerate exemptions`,'
	@echo 'and supply-chain/ goes in the diff beside the lockfiles.'

scripts:
	shellcheck tools/*.sh web/build.sh

wasm:
	./web/build.sh

web: wasm
	cd web && npm run dev

size: wasm
	@./tools/wasm-size.sh

# The import section of each shipped module is everything it can reach in the page,
# and it is pinned.
imports: wasm
	@./tools/wasm-imports.sh

# The only check that runs the compiled module. A call that reaches for a clock or a
# socket compiles for this target and panics when made, so nothing else can catch it.
smoke:
	@./tools/wasm-smoke.sh

# The only check that times the compiled module. The host's performance guards cannot
# see a regression that lives in the wasm build, and this is the number a visitor waits
# on. Needs Playwright and a Chromium; tools/wasm-perf.sh says where it looks.
perf: wasm
	@./tools/wasm-perf.sh

bench:
	$(CARGO) bench -p recite-core --bench lint

# What CI's `bench` job does, by hand. Save the baseline on the commit to measure
# against first:
#
#   git stash            # or check the base commit out
#   cargo bench -p recite-core --bench lint -- --save-baseline base --noplot
#   git stash pop
#   make bench-compare
bench-compare:
	$(CARGO) bench -p recite-core --bench lint -- --save-baseline head --noplot
	python3 tools/bench-compare.py

# Fuzzing, with cargo-fuzz and libFuzzer. The targets are in fuzz/, which is a workspace
# of its own because it needs a nightly toolchain; docs/FUZZING.md says what each one
# checks. A crash does not stop the run; the summary says which target failed and where
# the input that reproduces it was written.
#
#   make fuzz                                   every target, a minute each
#   make fuzz FUZZ_TIME=600 FUZZ_TARGETS="pdf docx"
#   make fuzz-cmin FUZZ_TARGETS=lint_plain      shrink a corpus a long run has grown
#
# FUZZ_TIMEOUT, FUZZ_SANITIZER and FUZZ_ARGS are passed through; tools/fuzz.sh says how.
FUZZ_TIME    ?= 60
FUZZ_TARGETS ?=

fuzz:
	@FUZZ_TIME=$(FUZZ_TIME) ./tools/fuzz.sh run $(FUZZ_TARGETS)

fuzz-list:
	@./tools/fuzz.sh list

fuzz-build:
	@./tools/fuzz.sh build $(FUZZ_TARGETS)

fuzz-seed:
	@./tools/fuzz.sh seed $(FUZZ_TARGETS)

fuzz-cmin:
	@./tools/fuzz.sh cmin $(FUZZ_TARGETS)

# Regenerate the two generated reporter and court tables. The generated files are checked
# in, so this is only needed when the upstream databases move.
import:
	@test -n "$(REPORTERS_DB)" -a -n "$(COURTS_DB)" || \
	  { echo "set REPORTERS_DB and COURTS_DB to the data/ directories of the two packages"; exit 2; }
	python3 tools/flp_import.py --reporters-db "$(REPORTERS_DB)" --courts-db "$(COURTS_DB)"


clean:
	$(CARGO) clean

install: build
	$(INSTALL) -d "$(DESTDIR)$(BINDIR)" "$(DESTDIR)$(DATADIR)"
	$(INSTALL) -m 0755 "$(TARGET)" "$(DESTDIR)$(BINDIR)/$(BIN)"
	$(INSTALL) -m 0644 recite.example.toml "$(DESTDIR)$(DATADIR)/recite.example.toml"
	$(INSTALL) -m 0644 README.md "$(DESTDIR)$(DATADIR)/README.md"
	# The reporter tables carry data under BSD-2-Clause, whose second clause asks that a
	# binary redistribution reproduce the notice with the distribution.
	$(INSTALL) -m 0644 $(LICENSES) "$(DESTDIR)$(DATADIR)/"
	@echo "installed $(DESTDIR)$(BINDIR)/$(BIN)"

uninstall:
	rm -f "$(DESTDIR)$(BINDIR)/$(BIN)"
	rm -f "$(DESTDIR)$(DATADIR)/recite.example.toml" "$(DESTDIR)$(DATADIR)/README.md"
	cd "$(DESTDIR)$(DATADIR)" 2>/dev/null && rm -f $(LICENSES) || true
	-rmdir "$(DESTDIR)$(DATADIR)" 2>/dev/null
	@echo "removed $(DESTDIR)$(BINDIR)/$(BIN)"

# The header above, whole: every comment line down to the first that is not one, so
# adding a target there needs nothing changed here.
help:
	@awk 'NR > 2 && !/^#/ { exit } /public-release[:]/ { next } NR > 2 { gsub(/\$$\$$/, "$$"); print }' $(MAKEFILE_LIST)
