#!/usr/bin/env bash
# What the GitHub Action does: get a `recite` for this runner, and run it.
#
# action.yml, at the root of the repository, is the Action; it has one step, which runs
# this. The logic is here rather than in the YAML so that shellcheck reads it with the
# other scripts, and so that it can be run by hand:
#
#   RECITE_VERSION=source RECITE_PATHS=briefs RUNNER_OS=Linux RUNNER_ARCH=X64 tools/action.sh
#
# Everything a workflow's author wrote arrives in the environment and is only ever used
# as an argument. None of it is interpolated into this script's text, which is where an
# input stops being data.
#
#   RECITE_VERSION    which recite to run:
#                       (empty)  the release this checkout of the Action is, read from
#                                Cargo.toml, so that `uses: …@v0.1.0` runs recite 0.1.0
#                       latest   the newest release
#                       1.2.3    that release (a leading `v` is accepted)
#                       source   build this checkout with cargo, which needs a toolchain
#   RECITE_PATHS      files, directories or links to lint, one to a line; `.` if empty
#   RECITE_SCHEMA     alwd, bluebook, indigo or mcgill; empty leaves it to recite.toml
#   RECITE_WARNINGS_AS_ERRORS   `true` to fail on warnings as well as errors
#   RECITE_ARGS       further arguments, split on white space
#   RECITE_RELEASES_URL   where the releases are, for a fork or a mirror. It defaults to
#                     this repository's, and the Action's own test points it at a
#                     directory.
#
# A release is fetched from RECITE_RELEASES_URL as recite-TARGET.tar.gz (.zip on
# Windows) with the SHA256SUMS published beside it, and is not run unless the two agree.
# That catches a download that was cut short or cached wrong. It is not a signature: the
# checksums come from the same place as the archive.
#
# The exit status is recite's own: 0 clean, 1 findings, 2 a failure of the tool, or of
# this script before recite ran. It is also written to the step's `status` output.
#
# Written for the bash a macOS runner has, 3.2: no `mapfile`, and an empty array is
# expanded as `${a[@]+"${a[@]}"}` because 3.2 calls a bare one unbound under `set -u`.
set -euo pipefail

releases=${RECITE_RELEASES_URL:-https://github.com/TGRGIT/recite-legal-linter/releases}
releases=${releases%/}
here=$(cd "$(dirname "$0")/.." && pwd)

die() {
  echo "::error title=recite::$*"
  exit 2
}

# The workspace's version, from this checkout's Cargo.toml: the one `version = "…"`
# line under `[workspace.package]`.
workspace_version() {
  sed -n '/^\[workspace\.package\]/,/^\[/s/^version = "\(.*\)"$/\1/p' "$here/Cargo.toml"
}

# The target triple a release was built for on this runner. The Linux builds are static,
# so one serves every distribution and every container.
runner_target() {
  case "${RUNNER_OS:-}/${RUNNER_ARCH:-}" in
    Linux/X64) echo x86_64-unknown-linux-musl ;;
    Linux/ARM64) echo aarch64-unknown-linux-musl ;;
    macOS/X64) echo x86_64-apple-darwin ;;
    macOS/ARM64) echo aarch64-apple-darwin ;;
    Windows/X64) echo x86_64-pc-windows-msvc ;;
    *) return 1 ;;
  esac
}

# The file is given on standard input, not by name. Handed a name with a backslash in
# it, which is every name on a Windows runner, sha256sum escapes the name and marks the
# line by putting a backslash in front of the checksum.
sha256() {
  if command -v sha256sum > /dev/null; then
    sha256sum < "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 < "$1" | cut -d ' ' -f 1
  fi
}

fetch() { # fetch URL FILE
  curl --fail --silent --show-error --location --retry 3 --output "$2" "$1"
}

# --- Which recite ------------------------------------------------------------------
version=${RECITE_VERSION:-}
[ -n "$version" ] || version=$(workspace_version)
version=${version#v}
case "$version" in
  latest | source) ;;
  *)
    # A version is the only input that becomes part of an address, so it is held to the
    # shape of one.
    if ! printf '%s\n' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.-]+)?$'; then
      die "version \"$version\" is not a release number, \"latest\" or \"source\""
    fi
    ;;
esac

# Asked before anything is fetched, so that a misspelt input costs no download.
strict=${RECITE_WARNINGS_AS_ERRORS:-false}
case "$strict" in
  true | false) ;;
  *) die "warnings-as-errors is \"$strict\"; it is true or false" ;;
esac

work="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/recite-action"
rm -rf "$work"
mkdir -p "$work"
# As bash spells it: on Windows RUNNER_TEMP is D:\a\_temp, and this is /d/a/_temp.
work=$(cd "$work" && pwd)

if [ "$version" = source ]; then
  command -v cargo > /dev/null \
    || die "version: source builds recite with cargo, and there is no cargo on this runner"
  cargo install --locked --path "$here/crates/recite-cli" --root "$work"
else
  target=$(runner_target) \
    || die "no release is built for ${RUNNER_OS:-an unknown system} ${RUNNER_ARCH:-}; use version: source"
  case "$target" in
    *windows*) asset="recite-$target.zip" ;;
    *) asset="recite-$target.tar.gz" ;;
  esac
  if [ "$version" = latest ]; then
    from="$releases/latest/download"
  else
    from="$releases/download/v$version"
  fi
  fetch "$from/$asset" "$work/$asset" \
    || die "could not download $asset from $from; is there a release $version?"
  fetch "$from/SHA256SUMS" "$work/SHA256SUMS" \
    || die "could not download SHA256SUMS from $from"
  want=$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$work/SHA256SUMS")
  [ -n "$want" ] || die "SHA256SUMS at $from does not list $asset"
  got=$(sha256 "$work/$asset")
  [ "$want" = "$got" ] || die "$asset does not match its checksum: SHA256SUMS says $want, the download is $got"
  case "$asset" in
    *.zip) unzip -q "$work/$asset" -d "$work" ;;
    *) tar -xzf "$work/$asset" -C "$work" ;;
  esac
fi

bin=$(find "$work" -type f \( -name recite -o -name recite.exe \) | head -n 1)
[ -n "$bin" ] || die "no recite binary in what was fetched"
chmod +x "$bin"
"$bin" --version

# --- Run it ------------------------------------------------------------------------
args=(--format github)
[ -z "${RECITE_SCHEMA:-}" ] || args+=(--schema "$RECITE_SCHEMA")
[ "$strict" = false ] || args+=(--warnings-as-errors)

# Split on white space and nothing else: `read` does not expand a `*` it is handed.
extra=()
if [ -n "${RECITE_ARGS:-}" ]; then
  read -r -a extra <<< "$(printf '%s' "$RECITE_ARGS" | tr '\r\n\t' '   ')"
fi

# One path to a line, so that "Matter 123/Opening Brief.docx" is one path.
paths=()
while IFS= read -r line || [ -n "$line" ]; do
  line="${line#"${line%%[![:space:]]*}"}"
  line="${line%"${line##*[![:space:]]}"}"
  [ -z "$line" ] || paths+=("$line")
done <<< "${RECITE_PATHS:-}"
[ "${#paths[@]}" -gt 0 ] || paths=(.)

# `--` ends the options, so a file whose name begins with a dash is still a file.
status=0
"$bin" "${args[@]}" ${extra[@]+"${extra[@]}"} -- "${paths[@]}" || status=$?
[ -z "${GITHUB_OUTPUT:-}" ] || echo "status=$status" >> "$GITHUB_OUTPUT"
exit "$status"
