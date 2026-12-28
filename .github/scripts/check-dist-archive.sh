#!/usr/bin/env bash
# Checks the release archive of the compiler (decision 0030 §4, §10):
#
# 1. its layout, and that its name carries the workspace version of `Cargo.toml`;
# 2. that `bin/backseat` and `lib/backseat/bin/ld.lld` are static executables (no program
#    interpreter, no `NEEDED` library, no `RUNPATH`; decision 0023 §7);
# 3. the smoke test: the archive unpacked in a plain `debian:12` container without network, Nix,
#    LLVM, Clang, LLD or musl, and without `BACKSEAT_LLD` and `BACKSEAT_MUSL_DIR`: `ld.lld` is not
#    on `PATH`, `backseat --version` prints the workspace version, `examples/hi.bs` prints `Hi` and
#    `examples/answer.bs` exits with status 42;
# 4. that the `hi` built in the container is a static PIE without program interpreter, `NEEDED`
#    library or `RUNPATH`.
#
# Both `dist.yml` and `release-compiler.yml` run it. Run it in the repository root inside the dev
# shell, which provides `llvm-readelf`; the smoke test needs Docker:
#
#   nix develop --no-update-lock-file --command \
#     .github/scripts/check-dist-archive.sh result/backseat-0.1.0-x86_64-unknown-linux-musl.tar.gz
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "usage: $0 <archive>" >&2
  exit 2
fi
# The plain `debian:12` image of the smoke test (12.15), pinned by digest as actions are pinned by
# SHA. It has no Nix, LLVM, Clang, LLD or musl.
debian_image='debian:12@sha256:b67460dbc208490b4a9bc304fbf64bdbba683ac535343686e2fe5639eeffd9e6'

archive="$(realpath "$1")"
name="$(basename "$archive" .tar.gz)"
workdir="$(mktemp -d)"
trap 'rm -rf "$workdir"' EXIT

version="$("$(dirname "$0")/workspace-version.sh")"

if [[ "$name" != "backseat-$version-x86_64-unknown-linux-musl" ]]; then
  echo "The archive $name.tar.gz is not named for the workspace version $version (expected backseat-$version-x86_64-unknown-linux-musl.tar.gz)." >&2
  exit 1
fi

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

status=0

# Fails the script at its end if the file $1, named $2 in messages, is not an ELF file or has a
# program interpreter, a `NEEDED` library or a run path.
check_static() {
  local path="$1" label="$2" ok=1
  if ! llvm-readelf --file-header "$path" > /dev/null; then
    echo "$label is not an ELF file." >&2
    status=1
    return
  fi
  if llvm-readelf --program-headers "$path" | grep -q 'INTERP'; then
    echo "$label has a program interpreter." >&2
    ok=0
  fi
  if llvm-readelf --dynamic "$path" | grep -Eq '\((NEEDED|RUNPATH|RPATH)\)'; then
    echo "$label needs shared libraries or has a run path:" >&2
    llvm-readelf --dynamic "$path" | grep -E '\((NEEDED|RUNPATH|RPATH)\)' >&2
    ok=0
  fi
  if [[ $ok -eq 1 ]]; then
    echo "$label: static ($(stat -c %s "$path") bytes)"
  else
    status=1
  fi
}

tar -xzf "$archive" -C "$workdir"
for file in bin/backseat lib/backseat/bin/ld.lld; do
  check_static "$workdir/$name/$file" "$file"
done

# The smoke test. The container runs as the current user, so that it can write the built programs
# into `$workdir/out` for the checks below; `/examples` is read-only.
mkdir "$workdir/out"
echo "Smoke test in $debian_image:"
docker run --rm --network none \
  --user "$(id -u):$(id -g)" \
  --env VERSION="$version" \
  --volume "$archive:/archive.tar.gz:ro" \
  --volume "$PWD/examples:/examples:ro" \
  --volume "$workdir/out:/out" \
  --workdir /out \
  "$debian_image" sh -euc '
    for tool in ld.lld lld clang gcc cc nix musl-gcc llvm-config; do
      if command -v "$tool"; then
        echo "$tool is on PATH." >&2
        exit 1
      fi
    done
    if [ -n "${BACKSEAT_LLD+set}${BACKSEAT_MUSL_DIR+set}" ]; then
      echo "BACKSEAT_LLD or BACKSEAT_MUSL_DIR is set." >&2
      exit 1
    fi
    mkdir /tmp/backseat
    tar -xzf /archive.tar.gz -C /tmp/backseat --strip-components=1
    backseat=/tmp/backseat/bin/backseat
    test "$("$backseat" --version)" = "backseat $VERSION"
    echo "--version: backseat $VERSION"
    "$backseat" build /examples/hi.bs -o hi
    test "$(./hi)" = Hi
    echo "hi.bs: prints Hi"
    "$backseat" build /examples/answer.bs -o answer
    answer_status=0
    ./answer || answer_status=$?
    test "$answer_status" -eq 42
    echo "answer.bs: exits with 42"
  '

# The `hi` that the archive's `backseat` linked is a static PIE (decision 0023 §7): an ELF file of
# type `DYN` with the flag `PIE` and nothing to load at startup.
hi="$workdir/out/hi"
check_static "$hi" "hi (built in the container)"
if ! llvm-readelf --file-header "$hi" | grep -Eq '^[[:space:]]*Type:[[:space:]]*DYN'; then
  echo "hi is not position independent (ELF type is not DYN)." >&2
  status=1
fi
if ! llvm-readelf --dynamic "$hi" | grep -Eq '\(FLAGS_1\).*PIE'; then
  echo "hi has no DT_FLAGS_1 entry with the flag PIE." >&2
  status=1
fi
if [[ $status -eq 0 ]]; then
  echo "hi (built in the container): static PIE"
fi
exit "$status"
