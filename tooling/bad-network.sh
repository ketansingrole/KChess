#!/usr/bin/env bash
# Makes this computer's network bad on purpose, to try KChess on it: docs/bad-networks.md.
#
#   sudo tooling/bad-network.sh 3g            a slow mobile link
#   sudo tooling/bad-network.sh hotel         jittery, lossy Wi-Fi
#   sudo tooling/bad-network.sh outage 5      nothing gets through for 5 s, then 3g again
#   sudo tooling/bad-network.sh off           back to normal
#
# Linux uses tc netem (and an ifb device for the download side), macOS uses dummynet through
# dnctl and pfctl. Windows has no built-in equivalent: use clumsy, as docs/bad-networks.md says.
# The whole interface is impaired, not only KChess: run `off` when done.
set -euo pipefail

profile=${1:-}
seconds=${2:-5}

rate_down= rate_up= delay_ms= jitter_ms= loss=
case "$profile" in
  3g) rate_down=400 rate_up=128 delay_ms=150 jitter_ms=20 loss=0 ;;
  hotel) rate_down=2000 rate_up=1000 delay_ms=40 jitter_ms=40 loss=2 ;;
  outage) ;;
  off) ;;
  *)
    sed -n '2,10p' "$0"
    exit 2
    ;;
esac

if [[ $EUID -ne 0 ]]; then
  echo "Run it with sudo: it changes how this computer's network behaves." >&2
  exit 1
fi

linux_off() {
  local nic=$1
  tc qdisc del dev "$nic" root 2>/dev/null || true
  tc qdisc del dev "$nic" ingress 2>/dev/null || true
  tc qdisc del dev ifb0 root 2>/dev/null || true
  ip link set ifb0 down 2>/dev/null || true
}

linux_shape() {
  local nic=$1 down=$2 up=$3 delay=$4 jitter=$5 lost=$6
  linux_off "$nic"
  modprobe ifb numifbs=1
  ip link set ifb0 up
  tc qdisc add dev "$nic" root netem delay "${delay}ms" "${jitter}ms" loss "${lost}%" rate "${up}kbit"
  tc qdisc add dev "$nic" handle ffff: ingress
  tc filter add dev "$nic" parent ffff: protocol all u32 match u32 0 0 action mirred egress redirect dev ifb0
  tc qdisc add dev ifb0 root netem delay "${delay}ms" "${jitter}ms" loss "${lost}%" rate "${down}kbit"
}

linux_blackhole() {
  local nic=$1
  linux_off "$nic"
  tc qdisc add dev "$nic" root netem loss 100%
}

mac_token=/var/run/kchess-bad-network.pf
# pf only evaluates an anchor its main ruleset refers to, and macOS's /etc/pf.conf refers to
# com.apple/* alone.
mac_anchor=com.apple/kchess-bad-network

mac_off() {
  pfctl -a "$mac_anchor" -F all 2>/dev/null || true
  dnctl -q flush 2>/dev/null || true
  if [[ -f $mac_token ]]; then
    pfctl -X "$(cat "$mac_token")" 2>/dev/null || true
    rm -f "$mac_token"
  fi
}

mac_rules() {
  printf 'dummynet in all pipe 1\ndummynet out all pipe 2\n' | pfctl -a "$mac_anchor" -f - 2>/dev/null
  if [[ ! -f $mac_token ]]; then
    pfctl -E 2>&1 | sed -n 's/^Token : //p' > "$mac_token"
  fi
}

mac_shape() {
  local down=$1 up=$2 delay=$3 lost=$4
  dnctl pipe 1 config bw "${down}Kbit/s" delay "$delay" plr "$(awk "BEGIN { print $lost / 100 }")"
  dnctl pipe 2 config bw "${up}Kbit/s" delay "$delay" plr "$(awk "BEGIN { print $lost / 100 }")"
  mac_rules
}

mac_blackhole() {
  dnctl pipe 1 config plr 1
  dnctl pipe 2 config plr 1
  mac_rules
}

case "$(uname -s)" in
  Linux)
    nic=${KCHESS_NIC:-$(ip route show default | awk '{ for (i = 1; i < NF; i++) if ($i == "dev") { print $(i + 1); exit } }')}
    [[ -n $nic ]] || { echo "No default route: set KCHESS_NIC to the interface to impair." >&2; exit 1; }
    case "$profile" in
      off) linux_off "$nic" ;;
      outage)
        linux_blackhole "$nic"
        echo "$nic: nothing gets through for ${seconds} s"
        sleep "$seconds"
        linux_shape "$nic" 400 128 150 20 0
        echo "$nic: back, as 3g"
        exit 0
        ;;
      *) linux_shape "$nic" "$rate_down" "$rate_up" "$delay_ms" "$jitter_ms" "$loss" ;;
    esac
    echo "$nic: $profile"
    ;;
  Darwin)
    case "$profile" in
      off) mac_off ;;
      outage)
        mac_blackhole
        echo "nothing gets through for ${seconds} s"
        sleep "$seconds"
        mac_shape 400 128 150 0
        echo "back, as 3g"
        exit 0
        ;;
      *) mac_shape "$rate_down" "$rate_up" "$delay_ms" "$loss" ;;
    esac
    echo "$profile"
    ;;
  *)
    echo "On Windows, use clumsy (docs/bad-networks.md)." >&2
    exit 1
    ;;
esac
