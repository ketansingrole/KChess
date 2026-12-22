# KChess 2.0, before and after

**Status: no measured cost grew past the gate.** The work of the 2.0 plan up to `ed50e55ef` was
compared with the commit the plan started from, `340d45ec5`. The comparison passed
`--fail-above 1.05` and every player budget of ADR [0216](../adr/0216-performance-budgets-and-the-real-window.md). Memory grew by about 1 MB.

## How it was measured

Two release builds with `--features bench`, with the same toolchain (1.100.1), on one
Apple M5 (10 cores), 2026-12-14, over `cargo xtask bench`'s scratch profiles and Lichess stand-in:

```sh
cargo xtask bench --build candidate=… --build baseline=… --runs 5 --seconds 30 --budgets --fail-above 1.05
```

The order of the two builds alternates between runs. One of the 120 measurements was left out
(candidate, run 1, `home-idle`): its window was covered.

## Results

Median of the runs, with the lowest and highest.

| Scenario | Draw, ms: before | after | Main thread busy, %: before | after | Memory, MiB: before | after |
| --- | --- | --- | --- | --- | --- | --- |
| `home-idle` | 1.68 (1.67–1.80) | 1.68 (1.64–1.94) | 0.01 (0.01–0.01) | 0.01 (0.01–0.01) | 146 (146–146) | 147 (146–147) |
| `local-clock` | 2.01 (2.00–2.03) | 2.02 (2.00–2.03) | 0.23 (0.22–0.23) | 0.23 (0.23–0.24) | 160 (159–161) | 161 (160–162) |
| `board-animation` | 1.53 (1.32–1.63) | 1.56 (1.33–1.65) | 10.17 (9.33–10.53) | 10.41 (9.38–10.71) | 163 (163–164) | 164 (164–165) |
| `analysis-engine` | 0.88 (0.85–0.92) | 0.89 (0.87–0.92) | 10.64 (10.30–11.05) | 10.68 (10.43–11.12) | 163 (163–163) | 163 (163–164) |
| `analysis-stepping` | 0.98 (0.97–0.99) | 0.99 (0.98–0.99) | 12.23 (12.05–12.27) | 12.29 (12.15–12.30) | 167 (167–167) | 168 (168–168) |
| `openings-shell` | 1.15 (0.52–1.17) | 1.17 (0.66–1.18) | 1.20 (0.76–1.22) | 1.21 (0.83–1.22) | 160 (160–161) | 161 (161–162) |
| `lichess-idle` | 3.47 (2.23–3.57) | 3.10 (2.08–3.61) | 0.06 (0.04–0.08) | 0.05 (0.04–0.06) | 150 (149–154) | 150 (150–152) |
| `lichess-game` | 1.12 (1.12–1.33) | 1.15 (1.13–1.39) | 3.20 (3.17–3.62) | 3.25 (3.22–3.68) | 158 (158–158) | 159 (159–159) |
| `lichess-tv` | 1.24 (1.17–1.43) | 1.19 (1.18–1.51) | 3.23 (3.06–3.52) | 3.10 (3.08–3.65) | 155 (155–155) | 156 (156–157) |
| `pages-tour` | 0.76 (0.71–0.78) | 0.75 (0.73–0.77) | 1.36 (1.33–1.42) | 1.37 (1.34–1.40) | 503 (499–506) | 502 (500–506) |
| `local-move` | 1.22 (1.19–1.49) | 1.47 (1.22–1.52) | 4.42 (4.32–4.89) | 4.83 (4.42–5.00) | 164 (164–164) | 164 (164–165) |
| `window-resize` | 1.40 (1.38–1.60) | 1.47 (1.43–1.50) | 0.55 (0.55–0.56) | 0.57 (0.54–0.57) | 148 (148–148) | 149 (148–149) |

| | Budget | Before | After |
| --- | ---: | --- | --- |
| Launch to the window, ms (`local-move`) | 500 | 138.8 (125.6–171.0) | 128.6 (119.8–130.6) |
| Launch to ready, ms (`local-move`) | 2000 | 170.0 (154.1–203.1) | 160.3 (152.5–163.4) |
| A move to its frame, 95th percentile, ms | 50 | 14.0 (13.9–14.6) | 13.8 (13.5–14.8) |
| A page opened, 95th percentile, ms | 100 | 18.8 (15.0–22.1) | 19.2 (17.4–20.0) |

- **What rose beyond its spread**: memory, by 0.6 to 0.9 MiB in six scenarios; the local clock's
  median latency, 6.1 to 7.5 ms; a local move's slowest frames, 4.27 to 4.34 ms. Each is inside its
  budget or far below a frame.
- **What rose within its spread**: a local move's median frame, 1.22 to 1.47 ms. The gate ignores
  a frame's rise under 1 ms.
- Single pages open in 5 to 38 ms at the median. Five samples each vary too much to rank them: Following took
  5.8 to 14.3 ms before and 9.7 to 13.5 ms after.

## The smallest window

The command still ended in an error, on both builds alike: `window-resize` asks the window down to
480×360 and macOS allowed it. That check is for Linux under Openbox, where CI runs it (ADR [0216](../adr/0216-performance-budgets-and-the-real-window.md)).
On macOS the scenario's resize does not go through the limit a player dragging the edge meets.

## Does a broken budget fail the run?

`a_launch_or_a_move_over_its_budget_fails` in `tooling/xtask/src/bench.rs` gives the gate figures
over each budget and expects an error. No real build was slowed on purpose.

## Not measured

- Queue depth, engine throughput, game import speed, the core service's start and incremental
  build times: this benchmark does not record them and no before-and-after was taken.
- Two windows analysing at once, and a very long PGN, as frame workloads.
- Windows, Linux and low-end hardware (`platforms.md`).
- The fixes committed after `ed50e55ef`.
