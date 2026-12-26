# Trying KChess on a bad network

The nightly `Bad networks` workflow measures the Lichess client through a simulated link
(`crates/kchess-core-lichess/tests/lichess/lichess_bad_networks.rs`). This page is for trying the
app itself on a link made bad on purpose. The numbers it should match are in
`docs/benchmarks/2026-12-10-slow-networks.md`.

Use a scratch profile (`cargo xtask app`) and a Lichess test account: a game lost on purpose
still counts.

## Making the network bad

### macOS and Linux

`tooling/bad-network.sh` impairs the computer's whole connection until you turn it off:

```sh
sudo tooling/bad-network.sh 3g          # 300 ms round trip, 400 kbit/s down, 128 kbit/s up
sudo tooling/bad-network.sh hotel       # 80 ms round trip with 40 ms jitter, 2 % loss
sudo tooling/bad-network.sh outage 5    # nothing gets through for 5 s, then 3g
sudo tooling/bad-network.sh off
```

Linux uses `tc netem` and an `ifb` device. Set `KCHESS_NIC` if the default route's interface is
not the one to impair. macOS uses dummynet (`dnctl`, `pfctl`) through the `com.apple/*` anchor
of the `/etc/pf.conf` macOS ships; a changed one must keep it. Network Link Conditioner (Xcode's
Additional Tools) does the same from System Settings, with presets such as "3G" and "Very Bad
Network", but cannot cut the link for a few seconds.

### Windows

Use [clumsy](https://jagt.github.io/clumsy/), run as administrator, with the filter
`outbound or inbound`:

- 3g: Lag 150 ms, Throttle 30 ms frames.
- hotel: Lag 40 ms, Drop 2 %, Out of order 2 %.
- outage: Drop 100 % for a few seconds, then back off.

## What to check

| Try | With | Expected |
| --- | --- | --- |
| Open a profile, the game list, the opening explorer | 3g | Everything loads. Large lists take longer but finish. |
| Play a blitz game against the computer on Lichess | hotel | Moves go through. No "Disconnected". |
| During a game, run `outage 5` | 3g | The game picks up again within about 20 s with the opponent's moves since. |
| During a game, switch Wi-Fi networks or toggle airplane mode for 5 s | normal | As above. |
| Leave the app on the home page through `outage 60` | 3g | The live parts come back on their own within seconds of the end. |
| Look up a Chess.com player | 3g | Their profile and games load. |

If something hangs or fails, the diagnostics (Help → Export diagnostics…) name the request and why it failed.
File it with the profile you used and what you did.
