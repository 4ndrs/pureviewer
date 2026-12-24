# Applying a Newest batch

[apply.rs](apply.rs) starts where [the watcher experiment](RESULTS.md)
ends, with verified changes to direct children. Run from this directory.

```sh
out=$(mktemp -d)
rustc --edition 2024 -D warnings -O apply.rs -o "$out/apply"
"$out/apply"
```

Two runs on Apple silicon, rustc 1.100.1. Each row starts with a fresh
synthetic index, then adds 51 consecutive batches of new screenshots.
Numbers below are ranges of the two runs’ **95th percentiles**. The program
prints median / p95 / max in nanoseconds.

| Initial cells | Added per batch | Worker update (µs) | Worker including snapshot (ms) | Reader swap (µs) |
| ---: | ---: | ---: | ---: | ---: |
| 80,000 | 1 | 1.58–3.29 | 0.14–0.29 | 0.08–0.25 |
| 80,000 | 64 | 8.46–16.96 | 0.19–0.28 | 0.13–0.25 |
| 800,000 | 1 | 1.83–4.63 | 4.13–12.03 | 0.46–0.67 |
| 800,000 | 64 | 70.00–92.88 | 11.85–12.43 | 0.54–0.67 |

A worker updates the path index and Newest order, then copies every cell
and builds inverse positions. The reader times only adopting a ready result
and relocating the highlight and scroll anchor. The worker retires the old
vectors. This excludes channel waits, input, layout, rendering and cache work.
The simulated parent, basename and modification time are integers. There
are **zero filesystem calls or decodes** in this stage. See the watcher
measurements for actual affected-path I/O. These timings cannot predict
time to display or prove smooth input.

Snapshot construction dominates. At 800,000 cells each snapshot alone takes
about 25.6 MB on this target, before index storage. Coalesce before publishing,
retain one pending result and keep the existing gesture hold. Benchmark real
path storage and memory limits before choosing this representation. Positions
grow with IDs ever assigned. Searching for a survivor can scan the previous
order on mass deletion. Bound both costs before shipping.

## Behavior checked before timing

- Two explicit directories contribute direct children. A repeated directory
  gives its children separate IDs. A verified same-directory rename to a vacant
  name keeps both IDs and can change rank. An overwrite bumps the preview
  version even with an unchanged timestamp. Production loaders must reject
  stale (session, occurrence, version) results.
- Following the top highlights a new first cell. Else preserve the highlighted
  and anchored occurrences independently, including while viewing an image.
  When the current image disappears, return to the gallery and highlight the
  next survivor in the previous order, then the previous survivor. If neither
  survives, use the first remaining cell or leave the empty gallery unselected.
- During discovery, live updates supersede late listings of either rename
  endpoint, replacements and deletions. A snapshot from a previous session is
  ignored. This assumes one ordered publisher per session and verified change
  batches. Missed events, duplicate hints, ambiguous moves and reconnects need
  reconciliation upstream. Equal times use allocation order here. Production
  must preserve source order for ties, including repeated directory inputs.
