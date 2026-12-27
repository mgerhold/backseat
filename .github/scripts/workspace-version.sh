#!/usr/bin/env bash
# Prints the `version` of `[workspace.package]` in `Cargo.toml` of the current directory, the
# version of the compiler and its release archive (decision 0030 §8). Fails if there is none.
set -euo pipefail

version="$(
  awk '
    /^[[:space:]]*\[/ { in_table = ($0 ~ /^[[:space:]]*\[workspace\.package\][[:space:]]*$/); next }
    in_table && /^[[:space:]]*version[[:space:]]*=/ {
      sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit
    }
  ' Cargo.toml
)"
if [[ -z "$version" ]]; then
  echo "Cargo.toml has no version in [workspace.package]." >&2
  exit 1
fi
echo "$version"
