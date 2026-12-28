#!/usr/bin/env bash
# Checks a compiler release tag (decision 0030 §8): the tag must be `v` followed by the `version` of
# `[workspace.package]` in `Cargo.toml`, and the root `CHANGELOG.md` must have a heading
# `## <version>`, optionally followed by a space and more text (`## 0.1.0 — preview`). Run it in
# the repository root; it needs only Bash and awk:
#
#   .github/scripts/check-release-tag.sh v0.1.0 [<notes file>]
#
# With a second argument, it writes the release notes to that file: the changelog section of the
# version, followed by the notice that built programs contain musl (decision 0030 §6). It prints
# the version on success and exits with status 1 if a check fails.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
  echo "usage: $0 <tag> [<notes file>]" >&2
  exit 2
fi
tag="$1"
notes="${2:-}"

version="$("$(dirname "$0")/workspace-version.sh")"

if [[ "$tag" != "v$version" ]]; then
  echo "The tag $tag does not match the workspace version $version of Cargo.toml (expected v$version)." >&2
  exit 1
fi

if [[ ! -f CHANGELOG.md ]]; then
  echo "There is no CHANGELOG.md in $PWD." >&2
  exit 1
fi

# The lines after the heading, up to the next `## ` heading, without leading blank lines.
section="$(
  awk -v heading="## $version" '
    index($0, heading) == 1 && (length($0) == length(heading) || substr($0, length(heading) + 1, 1) == " ") { found = 1; next }
    found && /^## / { exit }
    found && !started && /^[[:space:]]*$/ { next }
    found { started = 1; print }
  ' CHANGELOG.md
)"
if [[ -z "$(tr -d '[:space:]' <<< "$section")" ]]; then
  echo "CHANGELOG.md has no entry \"## $version\" (a heading with text below it)." >&2
  exit 1
fi

if [[ -n "$notes" ]]; then
  cat > "$notes" <<EOF
$section

---

Executables that \`backseat build\` produces for the default target \`x86_64-unknown-linux-musl\` contain the musl C library statically. musl is distributed under the [MIT license](https://git.musl-libc.org/cgit/musl/tree/COPYRIGHT), whose copyright notice must be kept in copies: if you distribute programs built with Backseat, include musl's copyright notice with them. The archive lists the licenses of everything it contains in \`share/doc/backseat/THIRD-PARTY-NOTICES\`.
EOF
fi
echo "$version"
