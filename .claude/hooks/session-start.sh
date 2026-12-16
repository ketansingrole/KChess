#!/bin/bash
set -euo pipefail

if [ "${CLAUDE_CODE_REMOTE:-}" != "true" ]; then
  exit 0
fi

cd "${CLAUDE_PROJECT_DIR:-.}"

link_skills() {
  local name=$1 url=$2 ref=$3
  local checkout="$HOME/.agents/repos/$name"
  [ -d "$checkout/.git" ] || git init -q "$checkout"
  GIT_TERMINAL_PROMPT=0 git -C "$checkout" fetch -q --depth 1 "$url" "$ref" || return 1
  git -C "$checkout" checkout -q --force FETCH_HEAD || return 1
  mkdir -p "$HOME/.claude/skills"
  local skill link
  for skill in "$checkout"/skills/*/; do
    link="$HOME/.claude/skills/$(basename "$skill")"
    [ -e "$link" ] && [ ! -L "$link" ] && continue
    ln -sfn "${skill%/}" "$link"
  done
}
link_skills tstack https://github.com/t3dotgg/tstack b4260d887cf22bd26617cdf86847138577d46414 \
  || echo "session-start: tstack skills unavailable" >&2
link_skills kstack https://github.com/ketansingrole/kstack main \
  || echo "session-start: kstack skills unavailable" >&2

gpui_packages=(pkg-config libasound2-dev libwayland-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan-dev)
missing=()
for package in "${gpui_packages[@]}"; do
  dpkg -s "$package" >/dev/null 2>&1 || missing+=("$package")
done
if [ "${#missing[@]}" -gt 0 ]; then
  sudo=""
  [ "$(id -u)" -eq 0 ] || sudo="sudo"
  $sudo apt-get update
  $sudo apt-get install -y "${missing[@]}"
fi

rustup toolchain install

hashes="${CARGO_HOME:-$HOME/.cargo}/registry/.session-start.sha256"
if ! sha256sum --check --status "$hashes" 2>/dev/null; then
  rm -f "$hashes"
  cargo fetch --locked
  sha256sum .claude/hooks/session-start.sh Cargo.lock rust-toolchain.toml > "$hashes" || rm -f "$hashes"
fi
