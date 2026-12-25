# Reading dates during discovery

[Investigation #178](https://github.com/4ndrs/pureviewer/issues/178) against
[32f7a40](https://github.com/4ndrs/pureviewer/tree/32f7a40b1682abe39b63ea39f7f49e211e734a2a).

**Keep sequential date reads for now.** On APFS, bulk enumeration cut the
median time to order 80,000 files from 153 to 66 ms, but delayed the first
sorted pair from 0.11 to 0.71 ms. Four readers halved the time to final
order at a cost of 68% more CPU time. Neither improved the first batch.
These local gains alone do not justify a second traversal implementation
or a larger pool of potentially blocked readers.

**Test bounded parallel reads further on slow shares.** After a pause on
one SMB share, four readers finished in 2.56–2.57 s versus 9.92–17.05 s
sequentially. Both published the first sorted pair in about 0.33 s.
In the rotating trials, four readers reduced median time to final order
from 6.95 to 5.57 ms, used 66% more CPU time and showed little change
in time to 32 decoded images. The small sample and uncontrolled workload
limit how far these results generalize.

## What the probe measured

A standalone Rust 1.100.1 release probe on arm64 macOS 27.3 used the
[progressive worker and complete sort](../../src/session/order.rs) from this
revision. It replaced repainting with publication timestamps and fed the first
two paths, then groups of 128, through a two-batch channel with live keys enabled.
It used a PNG extension filter. The app can show a singleton immediately and
[feed up to 4,096 paths per frame](../../src/session.rs). The probe measures
discovery and ordering without UI pacing, watcher setup or rendering.

- **Sequential** used the [directory walk](../../src/discovery.rs) and
  [target metadata](https://doc.rust-lang.org/std/fs/fn.metadata.html) per occurrence.
- **Entry** read [DirEntry metadata](https://doc.rust-lang.org/std/fs/struct.DirEntry.html#method.metadata)
  inline for regular files. On Unix this still costs a metadata lookup. A file
  type alone has no modification time.
- **Bulk** enumerated names, types, errors, returned attributes and modification
  times with [getattrlistbulk](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/man/man2/getattrlistbulk.2)
  in 64 KiB buffers. It used seconds and nanoseconds only when valid. Links
  needed target reads because both directory APIs report the link itself.
- **Four** dispatched path reads round-robin to four persistent threads and
  forwarded completed batches in source order. A slow member can delay its batch.

## Measurements

Each trial used a fresh process. The median tables use rotating method
order after a parity pass per method. No caches were flushed.
The 2,048-file control used 320 × 240 PNGs named `tile-0000.png` through
`tile-2047.png` with modification times of
`1700000000 + 2 × ((index × 97) mod 401)` Unix seconds. On the mounted
SMB share, macOS also created 2,048 hidden AppleDouble sidecars. The
filter excluded these from the sort. The APFS scaling run used 80,000
64 × 64 PNGs named with five digits, with date offsets of
`(index × 797) mod 1024` nanoseconds from the same second.

The first table shows median milliseconds from start to the first directory
entry (before filtering), the first publication with at least two images
and the final Newest first order.
“After entry” is the median interval from first entry to full order. CPU
is process user plus system time through probe thread exit. RSS is peak MiB.
Calls count explicit date lookups or bulk calls including EOF. These are
application counts. [XNU can emulate a bulk request](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/vfs/vfs_attrlist.c#L4164-L4175)
and no wire requests were traced.

| Folder / trials | Read | Entry | Sorted | Final | After entry | CPU | RSS | Calls |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| APFS 2,048 × 12 | Sequential | 0.08 | 0.10 | 2.99 | 2.91 | 3.95 | 2.65 | 2,048 |
| | Entry | 0.08 | 0.10 | 3.71 | 3.62 | 3.92 | 2.58 | 2,048 |
| | Bulk | 0.57 | 0.58 | 1.51 | 0.95 | 1.73 | 2.69 | 4 |
| | Four | 0.11 | 0.14 | 1.91 | 1.80 | 7.67 | 2.77 | 2,048 |
| APFS 80,000 × 4 | Sequential | 0.09 | 0.11 | 152.57 | 152.48 | 190.15 | 13.20 | 80,000 |
| | Entry | 0.09 | 0.11 | 196.26 | 196.17 | 204.36 | 13.27 | 80,000 |
| | Bulk | 0.69 | 0.71 | 66.05 | 65.33 | 70.47 | 13.26 | 89 |
| | Four | 0.12 | 0.16 | 76.25 | 76.14 | 320.02 | 13.35 | 80,000 |
| SMB 2,048 × 4 | Sequential | 4.10 | 4.12 | 6.95 | 2.84 | 3.84 | 2.64 | 2,048 |
| | Entry | 4.21 | 4.23 | 7.54 | 3.45 | 3.78 | 2.61 | 2,048 |
| | Bulk | 5.16 | 5.18 | 8.97 | 3.83 | 5.22 | 2.66 | 6 |
| | Four | 4.07 | 4.10 | 5.57 | 1.50 | 6.38 | 2.84 | 2,048 |

Separate 2,048-image runs measured concurrent thumbnail I/O and cancellation.
One thread opened and decoded the first 32 PNGs as discovered. This measures
contention without the app's resize, cache, upload or display. Cancellation
measured flag set to all threads joined after a requested 0.5 ms sleep.
The flag cannot interrupt a blocked call. A worker held inside one read
for at least 25 ms stayed occupied until released and published nothing.

| Folder | Metric (ms) | Sequential | Entry | Bulk | Four |
|---|---|---:|---:|---:|---:|
| APFS | Median to 32 decoded | 10.10 | 10.25 | 10.53 | 10.26 |
| | Median final with decodes | 3.84 | 4.54 | 1.81 | 2.28 |
| | Cancel median / max | 0.022 / 0.050 | 0.024 / 0.085 | 0.553 / 0.653 | 0.039 / 0.076 |
| SMB | Median to 32 decoded | 406.67 | 417.35 | 403.64 | 412.07 |
| | Median final with decodes | 13.94 | 14.34 | 16.26 | 12.70 |
| | Cancel median / max | 3.034 / 3.184 | 3.113 / 3.246 | 2.990 / 3.176 | 3.198 / 3.292 |

All 16 SMB cancellation runs stopped before delivering a directory entry
or making any date lookup or bulk call. Cancellation during an in-flight
SMB date lookup remains untested.

### SMB after a pause

Each row pairs the first run after a 62-second pause with an immediate
repeat. Times are **first / repeat** in milliseconds, in run order.
The workload on the share, competing activity and cache state were
uncontrolled. A pause cannot establish a cold cache.

| Read | Entry | Sorted | Final | After entry |
|---|---:|---:|---:|---:|
| Bulk | 4,419.14 / 8.77 | 4,419.20 / 8.95 | 19,220.93 / 17.67 | 14,801.78 / 8.90 |
| Four | 318.41 / 10.05 | 324.09 / 10.25 | 2,567.52 / 13.96 | 2,249.11 / 3.91 |
| Entry | 404.80 / 11.65 | 414.96 / 11.75 | 11,803.52 / 22.76 | 11,398.72 / 11.11 |
| Sequential | 319.28 / 8.34 | 329.19 / 8.37 | 17,045.11 / 18.52 | 16,725.84 / 10.18 |
| Bulk | 4,610.82 / 7.44 | 4,610.97 / 7.49 | 19,425.04 / 16.17 | 14,814.23 / 8.74 |
| Sequential | 313.28 / 9.19 | 322.77 / 9.30 | 9,923.49 / 17.05 | 9,610.20 / 7.86 |
| Four | 321.03 / 5.23 | 327.76 / 5.53 | 2,560.29 / 9.69 | 2,239.25 / 4.46 |

Bulk took 4.42–4.61 s to return the first entry and another 14.80–14.81 s
to finish after each pause. Six bulk calls cannot establish the number
of network round trips. Four readers finished sooner than sequential
reads in both run orders, with most of the difference after the first
entry. Before changing the worker budget, repeat these trials under
controlled load with concurrent thumbnail decodes and cancellation
after the first batch.

## Correctness and limits

- All four methods matched the directory sequence on both flat APFS fixtures.
  Timed runs used Newest first. In separate APFS checks on 2,048 images, the
  progressive worker matched the complete sort's keys and source indexes
  in both directions. On 80,000 images, the probe checked progressive
  Newest first and used `Order::extend` on the captured keys to check
  Oldest first, including ties and nanosecond differences.
- On SMB, all four parity passes matched the directory sequence and the
  complete sort for progressive Newest first and for Oldest first using
  captured keys. All 50 full SMB sorts had the same checksum of paths,
  keys and Newest first source indexes. Checksums include full paths and
  only compare runs on the same root.
- On the recursive APFS tree, sequential, bulk and four matched the complete
  sort in both directions through the progressive worker for all nine
  occurrences. A file link used its target date. A dangling link, directory
  loop and inaccessible subtree were skipped. A mode-000 file still had a date.
  An explicit repeat kept its own position. An absent path and an explicit path
  inside the inaccessible directory sorted last in source order both ways.
- Replacing a file between enumeration and sorting made entry and bulk hints
  stale for both copies of the path. Sending both occurrences again without
  hints at the next revision restored the complete sort. Keep
  [per-occurrence invalidation and revision checks](../../src/session/order.rs)
  and [refresh comparisons](../../src/opening/refresh.rs) for
  [#130](https://github.com/4ndrs/pureviewer/issues/130). A matching timestamp
  alone cannot prove unchanged contents. Re-read uncertain keys on the worker.
- The probe asserted zero sort reads for Original and Name. Keep those paths free
  of date requests. Preserve [#149](https://github.com/4ndrs/pureviewer/issues/149)
  by applying only current revisions through the existing publication gate.
  [Session](../../src/session.rs) and [gallery](../../src/gallery_tests/discovery.rs)
  tests cover switching during input, stalled reads, selected duplicates,
  partial scrolling and held interactions in
  [baseline CI](https://github.com/4ndrs/pureviewer/actions/runs/51773195321).
  The probes had no GUI. Any implementation still needs desktop testing,
  including outbound drags.

If revisited, retain the portable worker for explicit files, pipes, missing
or invalid attributes and unsupported filesystems. Apple does not promise
the same enumeration order. Replacing the walk can change ties and Original
even when every date matches. Do not mix directory APIs on one descriptor
or restart after publishing a prefix without reconciling occurrences.
Keep the [two-worker limit](../technical-notes.md#selection-discovery) across superseded requests.
Four readers per request could leave eight blocked reads in one window.
