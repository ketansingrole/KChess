#!/bin/bash
# Main's own build of the workspace, for a cloud container that starts with none: its first
# `cargo xtask check-fast` compiled every dependency again, a quarter of an hour (2026-12-25).
#
#   tooling/cloud-build.sh          unpack main's newest build into target/
#   tooling/cloud-build.sh pack F   build and write it to F (.github/workflows/cloud-build.yml)
#
# Cargo reuses a crate whose sources lie where they lay and are dated as they were, so the build is
# made at the path cloud containers check out to, from files dated 2000, and `restore` dates so every
# file that is still as it was in the commit built. One that differs is dated now, and Cargo builds
# its crate again.
set -euo pipefail

repository=ketansingrole/KChess
built=target/cloud-build-commit

cd "$(dirname "$0")/.."

pack() {
  mkdir -p target
  git rev-parse HEAD > "$built"
  date_sources
  cargo build -p xtask --locked
  cargo clippy --workspace --all-targets --features kchess-gpui/bench --locked -- -D warnings
  cargo clippy -p kchess-gpui --bin KChess --locked -- -D warnings
  # Never packed, and with the tests' own more than a runner's disk may hold.
  rm -rf target/debug/incremental
  cargo test --workspace --locked --no-run
  # KChess's own programs, its tests' above all, are two thirds of the size, and Cargo links again
  # the ones a run needs.
  find target/debug/build/kchess-* -type f -perm -u+x -size +1M \
    ! -name build_script_build ! -name '*.so' > target/left-out
  tar -cf - --exclude=target/tmp --exclude=target/debug/incremental --exclude='target/debug/kchess-*' \
    --exclude-from=target/left-out target | gzip -1 > "$1"
}

date_sources() {
  local commit
  commit="$(cat "$built")"
  git cat-file -e "$commit^{commit}" 2>/dev/null || git fetch -q --depth 1 origin "$commit"
  {
    git ls-files -z
    git ls-tree -rdz --name-only HEAD
  } | xargs -0 touch -h -c -d 2000-01-01T00:00:00Z
  # A deleted file shows in its folder's date.
  git diff --name-only -z --no-renames "$commit" |
    while IFS= read -r -d '' file; do printf '%s\0%s\0' "$file" "$(dirname "$file")"; done |
    xargs -0 -r touch -h -c
}

restore() {
  if [ "$(uname -sm)" != "Linux x86_64" ]; then
    echo "cloud-build: main keeps a build for Linux x86_64 alone" >&2
    exit 1
  fi
  if [ -d target/debug/build ]; then
    echo "cloud-build: target/ already holds a build"
    exit 0
  fi
  local run artifact work
  # Main's own runs alone: anyone's pull request can upload an artifact by the same name.
  run="$(gh api "repos/$repository/actions/workflows/cloud-build.yml/runs?branch=main&status=success&per_page=20" \
    --jq '[.workflow_runs[] | select(.event != "pull_request" and .head_repository.id == .repository.id)][0].id // empty')"
  [ -n "$run" ] || { echo "cloud-build: main has no build to reuse" >&2; exit 1; }
  artifact="$(gh api "repos/$repository/actions/runs/$run/artifacts" \
    --jq '[.artifacts[] | select(.name == "cloud-build" and (.expired | not))][0].id // empty')"
  [ -n "$artifact" ] || { echo "cloud-build: main's build has expired" >&2; exit 1; }
  mkdir -p target
  work="$(mktemp -d "$PWD/target/cloud-build.XXXXXX")"
  # shellcheck disable=SC2064
  trap "rm -rf '$work'" EXIT
  gh api "repos/$repository/actions/artifacts/$artifact/zip" > "$work/build.zip"
  unzip -p "$work/build.zip" | tar -xzf - -C "$work"
  mv "$work/$built" "$built"
  date_sources
  mv "$work/target/debug" target/debug
  echo "cloud-build: target/ holds main's build of $(cut -c1-12 "$built")"
}

case "${1:-restore}" in
  pack) pack "$2" ;;
  date) date_sources ;;
  restore) restore ;;
  *) echo "usage: $0 [restore | pack <file>]" >&2; exit 2 ;;
esac
