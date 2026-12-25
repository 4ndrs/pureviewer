# Re-sorting a loaded gallery

[Issue #186](https://github.com/4ndrs/pureviewer/issues/186) · [Measured revision](https://github.com/4ndrs/pureviewer/tree/dba72e1a1e73e898476c8e2560298b8cde8a6962) · macOS 27.3 arm64 · Rust 1.100.1, release

**Keep the old grid interactive, show a pending cue and swap once.** Reuse valid tiles within the existing budget. The main win is returning to a recently viewed order. A largely different viewport still needs decodes. Date reads deserve separate attention if local or remote measurements show they dominate, but this experiment gives no reason to persist keys.

## What was measured

A disposable headless probe used [Session and SortWorkers](../../src/session/order.rs), [Gallery and Tiles](../../src/gallery.rs) and egui `run_pass`. It submitted a sort directly to a loaded file selection and drew until settled. Elapsed milliseconds start at the request. Feedback means the first frame with a sorting cue or a changed grid. Apply means the first frame with the **final** order. Useful requires at least eight of fifteen final images. Settled requires all fifteen. CPU covers the whole process through settlement, excluding fixture setup and subsequent validation. Values are medians of five runs per variant, rounded independently.

| Request | Variant | Feedback | Apply | Useful | Settled | CPU | Tile jobs |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Name | Clear | 82 | 82 | 144 | 183 | 85 | 15 |
| | Keep | <1 | 83 | 124 | 163 | 85 | 13 |
| | Parts | <1 | 83 | 104 | 146 | 98 | 23 |
| Newest | Clear | 165 | 264 | 327 | 365 | 265 | 15 |
| | Keep | <1 | 244 | 285 | 324 | 244 | 13 |
| | Parts | <1 | 244 | 244 | 264 | 250 | 23 |
| Oldest | Clear | 164 | 244 | 307 | 367 | 246 | 15 |
| | Keep | <1 | 241 | 283 | 301 | 236 | 12 |
| | Parts | <1 | 237 | 237 | 237 | 240 | 20 |
| Name again | Clear | 82 | 82 | 143 | 185 | 92 | 15 |
| | Keep | <1 | 83 | 83 | 83 | 72 | 0 |
| | Parts | <1 | 83 | 83 | 83 | 80 | 9 |
| Burst | Clear | 204 | 282 | 339 | 377 | 280 | 15 |
| | Keep | <1 | 268 | 268 | 268 | 256 | 0 |
| | Parts | <1 | 266 | 266 | 266 | 258 | 0 |

- The Clear worker's metadata loop took 247 ms for Newest and 229 ms for Oldest, including 80,000 counted lookups each and key collection. Name made none. The burst made 91,190 median lookups including abandoned work. All variants finished with matching order checksums and valid inverse positions. The selected duplicate survived every observed publication.
- Clear took another 62 ms after applying the second Name order to show eight images and 103 ms to settle. Keep already had all fifteen. On the first Newest swap it had only two and took another 41 and 79 ms respectively.
- Parts first moved cells at 21 ms for Name and 63 ms for Newest. It overlapped decoding with sorting and settled earlier on first visits, but usually moved the grid four times and started ten extra jobs on Newest compared with Keep. The selected source fell within the **first** chunk, favorable to Parts. Newest apply ranges overlapped substantially (Keep 227–292 ms, Parts 226–356 ms).
- Maximum process peak RSS across runs was 31 / 45 / 60 MiB for Clear / Keep / Parts (`getrusage`). Worst observed egui pass during sorting or refill was 1.19 / 0.42 / 3.74 ms respectively, excluding sleeps. These are small-sample maxima. Sub-millisecond cue times mean submission in the first poll.

## How to repeat

1. In a temporary archive, generate 80,000 source slots numbered from zero. For each slot ending in 51 reuse its predecessor's path and timestamp. Otherwise use `pics/IMG{(i * 65537) % 80000}.png`, omitting files where `i % 100 == 99`. Write identical 512 × 384 RGB PNGs with each row equal to bytes 0–255 repeated six times. Set mtime to Unix second `1700000000 + ((i * 17971) % 80000) / 8` with integer division. This gives ties, 800 duplicate occurrences and 800 missing files.
2. Use a fresh process for each variant, rotating their order. Select source 10051, the second duplicate, disable follow-top and prefill the grid. Use 1280 × 768 points at 1×, 256-point cells, four thumbnail jobs, 512 MiB budget and a 16.67 ms target poll interval. Pin the selected row to the bottom on every publication in **all** variants. Run Name → Newest → Oldest → Name, then Newest → Oldest → Newest on consecutive frames as a single burst. Compare final source-order checksums and verify inverse positions and the selected occurrence.
3. Clear uses the existing order-ID invalidation and [150 ms cue](../../src/placeholder.rs). Keep skips the reset for these immutable, same-edge sources and forces visibility reconciliation even if the numeric range is unchanged. Show an immediate static cue, sampling date-read counts every six frames. Parts adds `Order::extend` after each 20,000 sources, appending untouched occurrences in prior relative order and completing the inverse map. Each snapshot covers all 80,000 entries. Only the last is globally ordered. Use a single latest-result slot and respect input holds. This is a comparison recipe, not a shipping order policy.

## Limits and safeguards

- Timing covers CPU draw submission and texture preparation. Texture deltas were discarded. No GPU, display, menu dispatch, physical input or network filesystem was measured. Concurrent work and warm filesystem caches affect timings. These figures cannot establish perceived responsiveness or an exact frame rate.
- An exploratory run without row pinning ended on different rows after partial swaps. [Gallery::order_changed](../../src/gallery.rs) clears the anchor. Preserve the current occurrence and its scroll position at publication, honoring any intervening navigation. Continue deferring changes during presses, drags, scrollbar grabs, menu use and search reordering as in [the viewer](../../src/main.rs).
- Preserve [occurrence identity](../../src/session.rs), invalidate changed or uncertain versions, retire incompatible textures, cancel stale jobs and reconcile visibility under the existing memory cap. Keep fresh date reads, missing-last and stable ties. Scope progress to the current request and discard superseded updates. A static cue works with reduced motion. No motion was measured.
- Still pending are live directory updates and timestamp reuse, actual edits during sorting, filtered grids, input holds, budget pressure, other platforms and native rendering. A loaded live directory can feed progressive workers and known times. The explicit selection here takes the complete worker path.

## Correctness follow-up on [32f7a40](https://github.com/4ndrs/pureviewer/tree/32f7a40b1682abe39b63ea39f7f49e211e734a2a)

**Start with feedback and anchor preservation. Keep clearing tiles across manual sorts until reuse includes a freshness check.** The earlier Keep numbers assume immutable files. A valid occurrence can now refer to different pixels.

A separate macOS debug probe used [headless viewer frames](../../src/test_ui.rs), synthetic PNGs and direct Original → Name requests. It recorded painted texture IDs and upload dimensions. Both reuse variants cancelled outstanding jobs and forced visibility reconciliation on a same-edge order change. One kept loaded tiles blindly. The other checked each candidate against a fresh [SourceVersion](../../src/loading.rs) synchronously as an experimental control. These checks provide no latency estimate for background validation.

| Scenario | Observed outcome |
| --- | --- |
| Load `z, z, a` in three columns, select the second `z`, start sorting, then overwrite `z` from 37 to 63 pixels square before publication without a watch event. | All variants kept the selected occurrence at final index 2. Clear uploaded all three again. Blind reuse still drew both old 37 px textures ten frames after the grid filled. Validation reused the unchanged 45 px `a` and uploaded two 63 px replacements. |
| Filter for `hit` with only `z-hit` loaded. During sorting queue a synthetic replacement and arrivals `a-hit` and `b` on a primary press. | Across all variants, five held frames retained the old order and one cell. After pointer cancellation the session had three files. The grid drew only `a-hit` and the updated `z-hit` (45 and 63 px), with the original occurrence selected. |
| In a 256-point square, select `z` in `z, y, y, x, w, v` and scroll 2¼ pages. Sort and click at (45, 180). | The second `y` started 64 points above the viewport. The current swap revealed `z` and the click opened it. A separate variant calling [restore_anchor](../../src/gallery.rs) for a visible, anchored grid with follow-top off kept the second `y` at −64 points and the click opened that occurrence. Selection stayed on `z` until the click in both runs. |

Nineteen existing tests passed on the unmodified revision and again with validation and anchor restoration. They covered [arrivals and edits](../../src/gallery_tests/arrivals.rs), [navigation and input holds](../../src/gallery_tests/discovery.rs), [filtered reordering](../../src/gallery_tests/search.rs), [duplicate selection and reflow](../../src/gallery_tests.rs) and [hard refresh](../../src/gallery_tests/refresh.rs). The combined probe used synthetic notifications. Real watcher delivery, native gestures, budget pressure and edits racing a background check remain unverified.

- Keep [publication holds](../../src/main.rs) and honor later navigation or Home. Resolve the latest anchor and selection separately by occurrence. During a [filtered rebuild](../../src/session/search.rs), a missing rank can be temporary. Allow [search](../../src/gallery/search.rs) to restore the anchor as matches arrive.
- For a reuse trial, check only candidates needed for visible matches off the UI thread. Require the same session, occurrence, edge and known matching version. Discard superseded results and invalidate on edits, removals or forced refresh. A [sort timestamp](../../src/session/order.rs) alone cannot establish freshness. Even matching metadata can hide new bytes on a stale mount, so keep hard refresh available.
- Preserve the [tile budget and retirement rules](../../src/gallery.rs). Hidden tiles compete for one eighth of the budget, capped at 64 MiB with at most 256 retained. Reconcile even when the visible range is unchanged, and recheck hidden candidates before display. Measure the extra checks against Clear before assuming the repeat-visit saving survives.
