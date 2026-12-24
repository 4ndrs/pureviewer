# File events and thumbnail readiness

For [#130](https://github.com/4ndrs/pureviewer/issues/130), start with
`notify` for direct children in directory mode. Use its events to decide which
paths need checking. The raw APIs gave no extra coverage in this trial.
Treat writes from the same client on mounted SMB as best effort. Provide an
explicit refresh for changes made elsewhere.

## What reached the viewer's machine

One [synthetic run](README.md) per filesystem on macOS 27.3 and Gentoo Linux
7.3.6. Both SMB clients watched the same test directory, confirmed by a unique
sentinel and final content checks in both directions. Each client took a turn
writing. **Neither observer on the other client received any change events**
during the seven operations and at least 3.3 seconds after the last deletion.
The opposite client could read the final bytes. A successful watch registration
doesn't establish cross-client delivery. See the [notify network filesystem
notes](https://docs.rs/notify/8.2.0/notify/#network-filesystems) and
[Linux inotify limitations](https://man7.org/linux/man-pages/man7/inotify.7.html).

Same-client event counts below show native path records / `notify` events.
They include temporary files, sidecars and paired move events. Read-only access
and open events are excluded.

| Operation | APFS | ext4 | macOS SMB | Linux CIFS |
| --- | ---: | ---: | ---: | ---: |
| Direct | 1/3 | 3/3 | 3/8 | 3/3 |
| Slow | 2/5 | 10/10 | 3/8 | 10/10 |
| Publish temporary file | 2/5 | 5/6 | 5/14 | 5/6 |
| Overwrite in place | 1/4 | 3/3 | 1/4 | 3/3 |
| Rename | 2/6 | 2/3 | 2/6 | 2/3 |
| Move out | 1/1 | 1/1 | 1/1 | 1/1 |
| Delete | 1/1 | 1/1 | 1/1 | 1/1 |
| Total | 10/25 | 25/27 | 16/42 | 25/27 |

- **Linux** on both filesystems reported create → modify → close-write for
  direct writes, eight modifies on the slow write and two modifies then
  close-write for overwrite. Publication appended moved-from and moved-to to
  the temporary file's direct sequence. A rename produced the same pair with
  a matching cookie. `notify` also sent Both after From and To. Move-out gave
  only From. Delete gave Remove.
- **macOS** combined create, extended metadata and content in one direct
  APFS record. Slow writes produced create + metadata, then another record
  including content. SMB also reported data for a `._` sidecar and split the
  main file's creation and content updates. Overwrite included create,
  metadata and content *again*. Publication and rename included a rename flag
  on each path, often mixed with older flags on the source. `notify` emitted
  Name(Any) for each side, without a pair. Move-out gave one such hint.
  Delete gave Remove. There was no close-write signal.

## Latency and work

First event in milliseconds from operation start, native / `notify`, excluding
sidecars. Publication starts with writing the temporary file.

| Operation | APFS | ext4 | macOS SMB | Linux CIFS |
| --- | ---: | ---: | ---: | ---: |
| Direct | 11.9/11.9 | 0.1/0.1 | 99.7/99.7 | 2.6/2.6 |
| Slow | 11.7/11.9 | 0.1/0.2 | 121.1/121.0 | 12.0/12.1 |
| Publish | 12.4/12.4 | 0.1/0.1 | 118.8/118.6 | 12.1/12.1 |
| Overwrite | 11.3/11.3 | 1.5/1.5 | 264.3/264.3 | 17.5/17.5 |
| Rename | 11.9/11.9 | 0.1/0.1 | 102.9/102.9 | 13.4/13.4 |
| Move out | 11.4/11.4 | 0.1/0.1 | 95.0/95.1 | 13.4/13.5 |
| Delete | 12.0/12.0 | 0.1/0.1 | 52.1/52.1 | 17.2/17.2 |

Two workers independently consumed the same `notify` stream. Each waited for
200 ms of quiet per PNG path with a 1 s cap from the first queued event.
One also acted immediately on close-write or an explicit destination (To).
Both retried incomplete decodes after 200, 400, 800 and 1600 ms. Fresh events
replaced pending retries. Both checked old and new names.

Milliseconds from completion of the writer operation to the first correctly
colored 160 × 90 thumbnail in memory, quiet / with hints. Move-out and delete
measure time to confirm absence. Each column uses the writer's own clock.

| Operation | APFS | ext4 | macOS SMB | Linux CIFS |
| --- | ---: | ---: | ---: | ---: |
| Direct | 231/231 | 210/10 | 226/223 | 518/316 |
| Slow | 233/233 | 207/7 | 221/223 | 531/321 |
| Publish | 217/214 | 208/7 | 246/247 | 516/317 |
| Overwrite | 228/228 | 207/6 | 226/229 | 525/333 |
| Rename | 223/223 | 208/7 | 251/248 | 514/314 |
| Move out | 216/216 | 200/200 | 226/226 | 206/206 |
| Delete | 217/217 | 199/199 | 229/229 | 204/204 |
| Path metadata calls per worker | 11 | 10 | 21 | 9 |
| Decode attempts per worker | 8 | 7 | 18 | 6 |

The direct write itself took 2, 4, 284 and 79 ms respectively. The 420 ms
pause in the slow write defeated the quiet timer on every mount. Each worker
tried 3, 2, 3 and 1 incomplete PNGs respectively before recovering. Each
ultimately produced five usable thumbnails, including the changed color after
overwrite and rename. macOS SMB added ten failed decodes per worker for
two AppleDouble sidecars. Exclude those before scheduling. Each attempt used
one explicit metadata check and at most one image open. Workers made zero
directory listings. These are application calls, not kernel or SMB packet counts.

The ~200 ms Linux gain supports using close-write and To as early hints.
Neither proves that a file is complete. Another event during decode must
invalidate the old result and schedule a trailing check. On ambiguous renames,
check both paths independently. A missing path during a disconnect needs
recovery before removing entries. Never turn a silent watcher into a guarantee.

These single observations use synthetic uncompressed PNGs and concurrent
workers sharing caches. They measure no UI rendering, 80,000-entry gallery,
queue overload, reconnect or long-term reliability. The probe uses unbounded
channels and prints diagnostics inside callbacks. Production needs bounded
work, generation checks and explicit recovery.
