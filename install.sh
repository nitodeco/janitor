#!/usr/bin/env bash
set -euo pipefail

fail() {
  printf 'Janitor: %s\n' "$*" >&2
  exit 1
}

main() {
  local mode=${1:-} time=${2:-03:00} arch archive metadata version digest
  case "$mode" in
    --help|-h)
      echo 'Usage: sudo bash install.sh [--no-agent | --agent [HH:MM]]'
      return
      ;;
    --agent)
      [[ $# -le 2 && $time =~ ^([01][0-9]|2[0-3]):[0-5][0-9]$ ]] || fail 'Expected --agent [HH:MM].'
      [[ ${SUDO_UID:-0} != 0 ]] || fail 'Run --agent with sudo from the non-root review account.'
      ;;
    --no-agent|'') [[ $# -le 1 ]] || fail 'Unexpected arguments.' ;;
    *) fail 'Expected --no-agent or --agent [HH:MM].' ;;
  esac

  (( EUID == 0 )) || fail 'Run this installer with sudo.'
  export PATH=/usr/sbin:/usr/bin:/sbin:/bin
  [[ $(uname -s) == Linux && -d /run/systemd/system && -x /usr/bin/apt-get ]] ||
    fail 'Requires Debian or Ubuntu with systemd and APT.'
  arch=$(uname -m)
  case "$arch" in
    x86_64|aarch64) ;;
    *) fail "Unsupported architecture: $arch. Use x86_64 or aarch64." ;;
  esac

  if [[ ! -x /usr/bin/unattended-upgrade || ! -x /usr/bin/python3 || ! -s /etc/ssl/certs/ca-certificates.crt ]] || ! command -v curl >/dev/null; then
    export DEBIAN_FRONTEND=noninteractive
    apt-get update
    apt-get install -y --no-install-recommends unattended-upgrades python3 curl ca-certificates
  fi

  mkdir -p /usr/local/bin
  workdir=$(mktemp -d /usr/local/bin/.janitor-install.XXXXXXXX)
  trap 'rm -rf -- "$workdir"' EXIT
  cd "$workdir"
  archive="janitor-$arch-unknown-linux-musl.tar.gz"
  metadata=$(curl -qfsSL --proto '=https' --retry 3 https://api.github.com/repos/nitodeco/janitor/releases/latest |
    python3 -I -c '
import json, sys
release = json.load(sys.stdin)
for asset in release["assets"]:
    if asset["name"] == sys.argv[1]:
        print(release["tag_name"], asset.get("digest"))
        break
' "$archive")
  read -r version digest <<< "$metadata"
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && $digest =~ ^sha256:[a-f0-9]{64}$ ]] ||
    fail "Missing release or SHA-256 digest for $archive."

  echo "Downloading Janitor $version for $arch..."
  curl -qfsSL --proto '=https' --retry 3 "https://github.com/nitodeco/janitor/releases/download/$version/$archive" -o "$archive"
  printf '%s  %s\n' "${digest#sha256:}" "$archive" | sha256sum --check -
  tar -xOzf "$archive" janitor > janitor.bin
  chmod 0755 janitor.bin

  if [[ $mode == --agent ]]; then
    ./janitor.bin install "$time"
  elif [[ -z $mode && -f /etc/systemd/system/janitor-review.service ]]; then
    mv -fT janitor.bin /usr/local/bin/janitor
    echo 'Updated the binary and kept the existing review account, schedule and service definitions.'
  else
    ./janitor.bin install --no-agent
  fi
  echo "Janitor $version installed. Check with sudo janitor status."
}

main "$@" </dev/null
