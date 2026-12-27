#!/usr/bin/env bash
# Checks the release archive of the compiler (decision 0030 §4, §10): its layout, and that
# `bin/backseat` and `lib/backseat/bin/ld.lld` are static executables (no program interpreter, no
# `NEEDED` library, no `RUNPATH`; decision 0023 §7). Run it inside the dev shell, which provides
# `llvm-readelf`:
#
#   nix develop --no-update-lock-file --command \
#     .github/scripts/check-dist-archive.sh result/backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <archive>" >&2
  exit 2
fi
archive="$1"
name="$(basename "$archive" .tar.gz)"
workdir="$(mktemp -d)"
trap 'rm -rf "$workdir"' EXIT

expected="$(
  cat <<EOF
$name/
$name/bin/
$name/bin/backseat
$name/lib/
$name/lib/backseat/
$name/lib/backseat/bin/
$name/lib/backseat/bin/ld.lld
$name/lib/backseat/x86_64-unknown-linux-musl/
$name/lib/backseat/x86_64-unknown-linux-musl/crti.o
$name/lib/backseat/x86_64-unknown-linux-musl/crtn.o
$name/lib/backseat/x86_64-unknown-linux-musl/libc.a
$name/lib/backseat/x86_64-unknown-linux-musl/rcrt1.o
$name/share/
$name/share/doc/
$name/share/doc/backseat/
$name/share/doc/backseat/LICENSE
$name/share/doc/backseat/THIRD-PARTY-NOTICES
EOF
)"
if ! diff -u <(echo "$expected") <(tar -tzf "$archive" | LC_ALL=C sort); then
  echo "The archive does not have the layout of decision 0030 §4." >&2
  exit 1
fi

tar -xzf "$archive" -C "$workdir"
status=0
for file in bin/backseat lib/backseat/bin/ld.lld; do
  path="$workdir/$name/$file"
  if llvm-readelf --program-headers "$path" | grep -q 'INTERP'; then
    echo "$file has a program interpreter." >&2
    status=1
  fi
  if llvm-readelf --dynamic "$path" | grep -Eq '\((NEEDED|RUNPATH|RPATH)\)'; then
    echo "$file needs shared libraries or has a run path:" >&2
    llvm-readelf --dynamic "$path" | grep -E '\((NEEDED|RUNPATH|RPATH)\)' >&2
    status=1
  fi
  if [[ $status -eq 0 ]]; then
    echo "$file: static ($(stat -c %s "$path") bytes)"
  fi
done
exit "$status"
