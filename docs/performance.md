# Local performance comparisons

Use the same quiet machine, power mode, Rust toolchain, build environment
and local temporary filesystem for both revisions. Close other builds.
Keep reports outside the checkout. Use Python 3.9 or later and the normal
[build dependencies](install.md). From a clean checkout containing the
workload, record a pinned release or full commit, a repeat and a control.

```sh
out=$(mktemp -d)
export CARGO_BUILD_JOBS=4
python3 scripts/performance.py run "$out/base.json"
python3 scripts/performance.py run "$out/repeat.json"
python3 scripts/performance.py run "$out/control.json" --delay-ms 10
python3 scripts/performance.py compare "$out/base.json" "$out/repeat.json"
python3 scripts/performance.py compare "$out/base.json" "$out/control.json"
```

From the candidate checkout in the same shell, run
`python3 scripts/performance.py run "$out/candidate.json"` and compare it
with the same base. For a release predating the harness, apply just the
harness diff to a disposable checkout of that tag. Retain the harness SHA
alongside the dirty revision. Never label this an unmodified release build.
A new baseline after outstanding fixes requires rerunning at the integrated
revision, including #425.

Each JSON file contains the revision, dirty flag, platform, compiler, build
command, fixture size, injected delay and individual trial results. Check the
revision and delay before comparing. Keep raw files private and strip any
local identifiers from shared summaries. The script does not identify the
machine or record custom Cargo flags. Use stock settings. To change the
default five trials or 4,096 files, pass e.g. `--trials 7 --files 32768` to
each run. Allow room for two sets of files and one anchor.

Each line gives the base and candidate medians with observed min/max ranges
and the absolute median change. Times are microseconds. SLOW flags an entire
candidate range above the base range. This is advisory. Repeat on an idle
machine, alternate build order and investigate noise before choosing any
per-machine tolerances. The unchanged comparison estimates variability. The
control sleeps before each input frame, so expect substantially higher
input and scrolling times. Validate reporting with
`python3 -B -m unittest discover -s scripts -p test_performance.py`.

## Measurement boundaries

Each trial starts a fresh release test process. It creates local 256 × 192
gradient PNGs in a temporary directory, then uses a 512 × 256 egui viewport,
512 MiB viewer budget, no preferences store, no prefetch, no watch budget,
still thumbnails and video disabled. Keep opt-in modes and any network
storage measurements separate. Cold means a fresh viewer or unseen tiles.
The filesystem cache stays warm from fixture creation.

- Startup runs from viewer setup to tessellation of the current image or
  the first two gallery tiles. Worker times end at the first successful
  image or thumbnail decode before channel delivery. Warm startup metrics
  time another frame with the content present. Recursive timing includes
  publishing both occurrences of the root and all descendants.
- Tab timing cycles from an empty tab to an unseen selection, then repeats
  with cached tiles. Scrolling moves down 20 rows from Home twice, waiting
  for selection movement and two textured cells at each step.
- Search types the anchor name and waits for both matches. Refresh replaces
  the nested set with newly named files and times F5 through publication in
  Original order. Sorting times menu confirmation through Name order.
  The trial verifies both copies of every replacement.
- Frame and input p95 and maximum cover gallery CPU work through tessellation,
  with input measured on event-bearing frames. Polling adds 1 ms sleeps to
  multi-frame operations. These measurements exclude native launch, device
  latency, GPU presentation and the compositor. Check visible responsiveness
  separately on each desktop.
- Peak KiB is the process high-water RSS including setup. Read counts cover
  cancellable image-reader calls, excluding filesystem metadata and other
  I/O. Inspect warm scrolling and idle reads for unexpected work. After a
  100 ms settling pause, idle counts redraws scheduled by frame repaint
  delays over 500 ms. This approximation excludes external wakeups.
