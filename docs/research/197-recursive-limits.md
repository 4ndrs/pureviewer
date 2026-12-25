# Recursive gallery watch limits

[Investigation #197](https://github.com/4ndrs/pureviewer/issues/197) · 2026-12-25 ·
[PureViewer 1b27bfd](https://github.com/4ndrs/pureviewer/tree/1b27bfd1a747c870adb634b8774193329600f12b)

**Keep recursive browsing uncapped.** The owner approved trying automatic
live updates with a shared budget of **4,096 distinct eligible directories
per process** on both platforms. Count the root itself. A tree with 4,096
direct child directories would therefore open in full as a snapshot with
manual Refresh. Other covered roots continue updating. The current viewer
still opens recursive roots as snapshots. This report changes no code.

At 4,097 directories Linux spent about 12 ms adding watches. Repairing
missed changes on macOS took 89–103 ms even with one stream. The trial
limit bounds Linux marks and the coverage index within the measured
scale. It cannot guarantee OS headroom, delivery or scan time. Before
shipping, compare this policy with uncapped macOS streams under the same
queue and recovery limits. FSEvents alone supplies no directory threshold.

## What consumes the budget

- **Linux.** One [inotify instance](https://man7.org/linux/man-pages/man7/inotify.7.html)
  has a file descriptor and queue. [Adding the same inode](https://man7.org/linux/man-pages/man2/inotify_add_watch.2.html)
  reuses its mark within that instance. Another instance pays again.
  Watch and instance limits are shared across processes for the user.
  The kernel [charges the creating user and sets queue capacity at creation](https://github.com/torvalds/linux/blob/v6.18/fs/notify/inotify/inotify_user.c#L604-L708).
  Process RSS excludes the [mark and pinned inode](https://github.com/torvalds/linux/blob/v6.18/fs/notify/inotify/inotify_user.c#L40-L47).
  Even below the cap, handle `ENOSPC` on addition and
  [instance or descriptor exhaustion](https://man7.org/linux/man-pages/man2/inotify_init.2.html).
- **macOS.** [FSEvents](https://developer.apple.com/library/archive/documentation/Darwin/Conceptual/FSEvents_ProgGuide/UsingtheFSEventsFramework/UsingtheFSEventsFramework.html)
  covers descendants from a root stream. We found no equivalent
  per-descendant quota. [notify 8.2.2](https://github.com/notify-rs/notify/blob/603674a8c7b7dfa396b2cc9925f75606a18bf295/notify/src/fsevent.rs#L285-L310)
  uses file events from the current time, stops and restarts the stream
  for individual path changes and [filters paths in the callback](https://github.com/notify-rs/notify/blob/603674a8c7b7dfa396b2cc9925f75606a18bf295/notify/src/fsevent.rs#L545-L576).
  Many roots, bursts and reconciliation still cost work.

## Measured on local synthetic trees

### Native smoke tests

[Earlier probes at b60cfd5](https://github.com/4ndrs/pureviewer/issues/197#issuecomment-8045770756)
used three fresh processes per row. Create the root and 16 or 256 empty
children before timing. Measure instance creation plus `IN_CREATE | IN_MOVED_TO`
registration on each directory, or creation through start of one root
stream with FileEvents, NoDefer and zero latency. Write a one-byte
`same.png` in each child, rename a populated sibling into the root, then
drain for one second. Count distinct relative paths per run.

| Backend | Directories | Marks or streams | Setup ms, median (range) | New paths across runs |
| --- | ---: | ---: | ---: | ---: |
| inotify | 17 | 17 | 0.047 (0.046–0.047) | 48/48 |
| inotify | 257 | 257 | 0.670 (0.663–0.694) | 768/768 |
| FSEvents | 17 | 1 | 0.889 (0.483–1.071) | 48/48 |
| FSEvents | 257 | 1 | 0.784 (0.623–13.230) | 768/768 |

All twelve runs reported the incoming directory. None reported its existing
child or signaled overflow or drops. Peak RSS grew 0–128 KiB during setup,
too noisy to estimate marginal memory.

### Discovery and native registration

At 1b27bfd, run five fresh processes per size and mode against freshly
created, warm trees. Use [recursive discovery](../../src/discovery.rs#L98-L145)
with a PNG extension check. Put a tiny valid `same.png` in three of every
four leaves. Include hidden entries and a descendant directory symlink.
Linux used 256 or 4,096 immediate children on ext4. macOS spread 240 or
4,080 leaves across 16 groups. All scans matched the expected paths.

Medians in milliseconds. “First” ends at the first candidate callback
and includes setup. Linux added a hook before each listing, so the watched
walk includes registration. The macOS walk excludes stream
startup. Compare within each platform.

| Platform | Dirs | PNGs | Setup | First snapshot | First watched | Walk snapshot | Walk watched |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Linux | 257 | 192 | 0.766 | 0.117 | 0.138 | 1.854 | 2.709 |
| Linux | 4,097 | 3,072 | 12.392 | 0.386 | 0.859 | 33.233 | 47.097 |
| macOS | 257 | 180 | 0.466 | 0.082 | 0.565 | 4.168 | 4.119 |
| macOS | 4,097 | 3,060 | 0.532 | 0.136 | 0.695 | 69.725 | 71.010 |

Linux added one descriptor and exactly 257 or 4,097 marks in
`/proc/self/fdinfo`. Process RSS grew 116–176 KiB or 780 KiB respectively.
Closing the instance took a median 4.383 or 6.852 ms and released the
marks. Starting one macOS stream added 96–112 KiB RSS. We counted three open
descriptors below 512 throughout. Teardown took 0.066–0.192 ms.
These probes bypassed the viewer’s notification queues and rendering.

### First software-painted thumbnail

Instrument the release build from [opening](../../src/opening.rs#L170-L187)
to the first [gallery](../../src/gallery.rs) thumbnail painted into an
800 × 600 software buffer. Follow the [#177 method](https://github.com/4ndrs/pureviewer/blob/df020df13d08bd5d1077e678b1e9bc58532d72b7/docs/research/directory-startup.md#L84-L90)
with Original order and 60 Hz frames. Require over 1,000 nontransparent
pixels from the decoded thumbnail’s clipped egui mesh. Include native
registration. Exclude event processing, GPU presentation and input latency.

| Platform | Dirs | Snapshot ms, median (range) | With registration ms, median (range) |
| --- | ---: | ---: | ---: |
| Linux | 257 | 34.235 (34.163–34.265) | 34.252 (34.188–34.370) |
| Linux | 4,097 | 34.375 (34.341–34.525) | 34.387 (34.314–34.601) |
| macOS | 257 | 51.270 (50.734–79.312) | 51.389 (50.692–70.077) |
| macOS | 4,097 | 51.280 (50.535–51.869) | 51.216 (50.939–51.677) |

Each size and mode used five fresh processes on Linux (1 × 1 PNGs,
inline inotify) and six on macOS (256 × 192 PNGs, one root stream).
In the larger Linux runs only 915–925 of 4,097 watches were installed
at first paint. The ranges overlap within each comparison. Small costs
could be hidden by frame scheduling.

### Delivery and recovery

- **Bursts.** One new path per leaf reached inotify in all three trials
  per size (256/256 and 4,096/4,096 each). FSEvents reported 1,200/1,200
  and 20,400/20,400 across five runs. Median time from the first
  write through draining on macOS was 26.9 and 287.8 ms, peaking at
  640.0 ms. No native loss flags appeared. The larger bursts exceeded
  the viewer’s [1,024 pending paths](../technical-notes.md#folder-notifications).
  Whether these overflow in practice depends on concurrent draining.
- **Setup and moves.** Linux enumeration saw one of two concurrent writes.
  inotify saw both. On macOS, adding and removing files in an already
  visited folder left the scan stale in both directions. The stream
  reported both. Both platforms needed a scan for an incoming directory’s
  existing image. A Linux rename paired by cookie kept the child watch.
  After a move out, that mark still delivered external writes until removed.
- **Injected loss.** Dropping eight of sixteen paths in a simulated Linux
  consumer queue and rescanning recovered all eight (median 1.8 and
  32.4 ms). The macOS model ignored a move out and an addition, then
  simulated a dropped-event signal. A full walk restored the expected
  set and preserved a selected path (6.4–8.5 and 89.1–103.2 ms in two
  trials per size). Viewer selection still needs testing.
- **Fallback.** A test budget of eight rejected directory nine on both
  systems. Discovery still found every image. Repeated and overlapping
  roots reused directory identities while contributing separate
  occurrences. A separately watched shallow root inside the tree still
  received a write. On Linux, injecting `ENOSPC` released exclusive
  recursive marks and kept both overlapping and independent shallow
  watches. A fresh scan found missed arrivals.
- **Replacement.** A replacement macOS stream received a write while an
  older scanner was deliberately paused. Renaming a root on the same
  volume produced RootChanged with WatchRoot enabled. With the flags
  used by notify it produced an item rename instead. Re-registering the
  recreated root, listing it and writing again worked at both sizes.
  [notify translates ordinary renames to Any](https://github.com/notify-rs/notify/blob/603674a8c7b7dfa396b2cc9925f75606a18bf295/notify/src/fsevent.rs#L190-L197).
  The [current root checks](../../src/watch.rs#L51-L115) do not treat
  this as a definite removal. Recheck identity on ambiguous root events.

## Proposed implementation order

### 1. Establish traversal boundaries

Implement [depth parsing and traversal](https://github.com/4ndrs/pureviewer/issues/218)
before adding watches. The owner approved trying live updates for positive
`--max-depth N` under the same budget and fallback. Restart at depth zero
for each root. List and count only directories shallower than N. At one,
only the supplied directory needs coverage. Apply the same boundary to
incoming subtrees, moves and Refresh. Zero retains explicit files only.

### 2. Make recursive Refresh work without notifications

[Refresh #210](https://github.com/4ndrs/pureviewer/issues/210) should
work from the gallery and image view, including above the watch budget.
Today [session routing](../../src/session.rs#L41-L110) uses the immediate
parent and basename. [Refresh](../../src/opening/refresh.rs#L383-L446)
lists shallowly and [repeated inputs](../../src/session.rs#L416-L487)
replay basenames. Key each contribution by argument position and full
relative path. Keep `a/same.png` and `b/same.png` distinct, preserve
repeated roots and leave explicit file occurrences independent.

Reconcile off-thread in bounded batches. Record which directories were
fully read. The current walker skips unreadable descendants, so a missing
result alone cannot prove deletion. Retain prior entries below failed
listings, verify parent identity before applying removals and keep the
current image, search, sort and scroll anchor where possible. If removal
is confirmed, prefer a surviving neighbor in the old order. Compare
versions and date keys as needed. Keep decoding demand-driven.
[Hard Refresh](../technical-notes.md#folder-notifications) should also
replace registrations and invalidate cached pixels on each first
successful listing. Use ordinary comparisons on catch-up passes.

### 3. Make incomplete coverage visible

[Status #211](https://github.com/4ndrs/pureviewer/issues/211) could show
“Checking folders…” while recovering, then “Snapshot · Refresh” with a
short reason such as “Folder limit reached” or “Folder unavailable”.
In mixed selections use “2 folders need refresh” with details by argument
number and a keyboard-accessible retry. Keep healthy roots active.
Clear warnings after verified recovery or collection replacement.
A successful manual scan with no watcher stays a snapshot. Avoid implying
that a healthy registration guarantees delivery. [Earlier cross-client
tests](https://github.com/4ndrs/pureviewer/issues/130#issuecomment-8034310294)
found silent misses.

### 4. Try [automatic coverage during discovery #256](https://github.com/4ndrs/pureviewer/issues/256)

- Admit recursive roots in argument order, without evicting healthy roots.
  Reserve each distinct directory during traversal, including empty ones.
  Avoid a counting pass. Skip dot entries and descendant directory symlinks.
  Share registrations by verified device and inode within an instance,
  retaining all logical routes. Charge each instance separately and keep
  retiring reservations until teardown. Preserve explicit shallow watches
  outside the recursive budget, even inside a downgraded root.
  [Current requests](../../src/session.rs#L293-L300) have one depth.
  The mixed probes model independent registrations.
- On Linux register non-recursively before each listing. The built-in
  [recursive backend](https://github.com/notify-rs/notify/blob/603674a8c7b7dfa396b2cc9925f75606a18bf295/notify/src/inotify.rs#L385-L420)
  walks separately and [follows links by default](https://github.com/notify-rs/notify/blob/603674a8c7b7dfa396b2cc9925f75606a18bf295/notify/src/config.rs#L117-L124).
  On macOS batch root paths before listing, then filter descendant events
  by eligible routes. If coverage fails during startup, growth or reconnect,
  detach the entire affected recursive root. Release only unshared
  registrations, discard its queued changes and finish discovery as a
  snapshot. Retry admission on Refresh.
- Queue and recheck paths touched during setup. Register and enumerate
  incoming subtrees. Invalidate old routes before releasing moved or
  deleted directories. Verify both ends of a rename before preserving
  identity. Reconcile all roots sharing a dropped stream, overflowing
  instance or registration gap, including downtime during a stream restart.
  Recheck names changed after a scan began before committing its results.
  Scope a known local failure to its affected roots. Coalesce requests
  into one catch-up pass, retain newer events and fall back if coverage
  still cannot be verified. No polling or focus scans.
- On a detected return or Refresh, verify the original device, reattach
  and reconcile before clearing the warning. Keep prior entries if the
  device differs and require reopening to adopt it. Tag work by session
  and registration generation. [Cancel obsolete work](../../src/opening.rs#L170-L224)
  between operations, discard late batches and release native handles
  off the UI thread. A blocked syscall may still occupy a worker. Keep
  [worker and queue bounds](../technical-notes.md#folder-notifications)
  and let independent roots progress when capacity remains.

The proposed [recursive picker](https://github.com/4ndrs/pureviewer/issues/241)
should reuse the same policy as unlimited `-r`.

## Checks before enabling by default

1. Test 4,095, 4,096 and 4,097 directories across multiple windows.
   Grow an empty directory tree across the cap, move subtrees between
   roots, then shrink and retry. Compare every occurrence with an
   independent manifest. Verify mark counts and stream release on close.
2. Inject permission and descriptor failures, blocked listings, stale
   callbacks, stream restarts and repeated loss while sorting. Verify a
   healthy root keeps updating, replacement wins and incomplete reads
   never erase the old grid. No OS limits were changed or exhausted.
3. Repeat with the actual notify queues, cold and slow storage, deep
   trees, many files in one directory and a late first candidate.
   Measure request to first presented thumbnail, input latency, peak
   memory and recovery time under writes. Check gallery and image view,
   keyboard retry, small windows, high scaling and loading overlays.
   Real network disconnects and reconnects remain untested here.
