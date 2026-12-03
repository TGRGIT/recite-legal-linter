#!/usr/bin/env bash
# One built `recite`, packaged the way a release publishes it.
#
#   tools/package.sh VERSION TARGET BINARY OUT_DIR
#
# Writes OUT_DIR/recite-TARGET.tar.gz, or recite-TARGET.zip for a Windows target, and
# prints its path. The archive holds one directory, recite-VERSION-TARGET/, with the
# binary and what has to travel with it: the README, the example configuration, both
# licences and THIRD-PARTY-NOTICES.md. The notices are not a courtesy. The reporter and
# court tables compiled into the binary carry data under BSD-2-Clause, whose second
# clause asks a binary redistribution to reproduce the notice, which is why `make install`
# copies the same files.
#
# The archive's name has no version in it, so that
# releases/latest/download/recite-TARGET.tar.gz is one address that always works; the
# directory inside has, so that two releases unpacked side by side stay apart.
#
# .github/workflows/release.yml calls this once per target, and
# .github/workflows/action-test.yml calls it to make the release that tools/action.sh is
# then pointed at, so the thing the Action unpacks is the thing a release contains.
#
# Written for the bash a macOS runner has, 3.2, as tools/action.sh is.
set -euo pipefail

[ "$#" -eq 4 ] || {
  echo "usage: tools/package.sh VERSION TARGET BINARY OUT_DIR" >&2
  exit 2
}
version=$1 target=$2 binary=$3 out=$4
root=$(cd "$(dirname "$0")/.." && pwd)

[ -f "$binary" ] || {
  echo "package: $binary is not a file" >&2
  exit 2
}

name="recite-$version-$target"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$name" "$out"
out=$(cd "$out" && pwd)

case "$target" in
  *windows*) exe=recite.exe ;;
  *) exe=recite ;;
esac
cp "$binary" "$stage/$name/$exe"
chmod 0755 "$stage/$name/$exe"
for f in README.md recite.example.toml LICENSE-MIT LICENSE-APACHE THIRD-PARTY-NOTICES.md; do
  cp "$root/$f" "$stage/$name/$f"
done

case "$target" in
  *windows*)
    archive="$out/recite-$target.zip"
    rm -f "$archive"
    # 7-Zip is on the hosted Windows image; `zip` is what most other machines have.
    if command -v 7z > /dev/null; then
      (cd "$stage" && 7z a -tzip -bso0 -bsp0 "$archive" "$name")
    else
      (cd "$stage" && zip -q -r "$archive" "$name")
    fi
    ;;
  *)
    archive="$out/recite-$target.tar.gz"
    # Without this, macOS's tar adds a `._name` file beside each file that has extended
    # attributes, and every other system unpacks them as litter.
    COPYFILE_DISABLE=1 tar -czf "$archive" -C "$stage" "$name"
    ;;
esac
echo "$archive"
