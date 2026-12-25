# Time to the first gallery thumbnail

[Issue #177](https://github.com/4ndrs/pureviewer/issues/177) asks why a known
folder can take time to return even one entry. Keep the existing asynchronous
[discovery](../../src/discovery.rs) and [waiting message](../usage.md#thumbnail-gallery).
A faster sort or decoder cannot shorten a blocked first iterator call.

## Measurements

Each cell gives **after idle / immediate repeat** in milliseconds. Each
number is one observation. Open and read are separate call durations.
Entry, path, decoded and drawn are elapsed since the opening request.

| Storage | Open | Read | Entry | Eligible path | Decoded | Drawn offscreen |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| macOS local | 0.029 / 0.016 | 0.083 / 0.079 | 2.407 / 2.201 | 2.438 / 2.206 | 20.239 / 35.496 | 39.420 / 57.754 |
| Linux local | 0.011 / 0.012 | 0.305 / 0.304 | 0.928 / 0.933 | 0.944 / 0.944 | 19.506 / 19.513 | 34.408 / 34.452 |

A separate native C process timed `opendir` and `readdir` through the first
entry other than `.` and `..`. It stopped before checking eligibility.

| Storage | Open | Read |
| --- | ---: | ---: |
| macOS local | 0.025 / 0.014 | 0.092 / 0.078 |
| Linux local | 0.012 / 0.009 | 0.286 / 0.264 |

The local iterator returned within 0.31 ms on both systems. Even when the
first eligible path arrived sooner on the Mac repeat, the thumbnail reached
a later frame. These short runs illustrate why a decode timestamp cannot
stand in for a visible thumbnail.

## Method and limits

- Used the same synthetic layout for every test. Each flat directory had
  2,048 ordinary files with numbered names and identical 937-byte, 320 × 240
  PNG content. Every entry was eligible. Mixed folders can require more work.
- Built temporary release probes from
  [32f7a40](https://github.com/4ndrs/pureviewer/commit/32f7a40b1682abe39b63ea39f7f49e211e734a2a)
  on macOS 27.3 and Linux 7.3.6. Started a fresh process for every observation,
  with no preferences store. Timed a single shallow directory in original
  order, excluding process launch and window creation.
- Used monotonic timestamps at [submission](../../src/opening.rs),
  around `read_dir` and the first `next()`, then after the first candidate
  passed the regular-file and image checks. Time before open includes worker
  startup and folder recognition.
- Ran the [viewer](../../src/main.rs) draw loop at a target of 60 Hz with an
  800 × 600 viewport. Recorded the first successful [thumbnail](../../src/gallery.rs)
  worker result separately. For the first gallery image mesh, sampled its
  texture into a software buffer within the clip rectangle and checked for
  over 1,000 nontransparent pixel writes. The last column includes frame
  scheduling and this draw. Native GPU presentation and display latency remain
  unmeasured.
- Left each local control idle for at least 60 seconds, using separate
  directories for native and app probes. No cache flushes, remounts or
  settings changes. Idle time does not establish a cache miss.

## Network comparison pending

Local controls cannot establish what delays the first entry on a share.
Run the same probes on a synthetic directory exposed through both clients.
In separate rounds, leave the directory idle for at least 60 seconds, run
the macOS SMB pair followed by the Linux CIFS pair, then reverse the order
after another idle period. Repeat for the native probe.

If the delay also appears in C, the application and its sort are unnecessary
to reproduce it. Apple's published SMB client can use the same enumeration
routine for [directory reads](https://github.com/apple-oss-distributions/SMBClient/blob/99da2d9a4bbe17cde3cee382ad3edc16e25f5535/kernel/smbfs/smbfs_vnops.c#L9571-L9585)
and [bulk attribute reads](https://github.com/apple-oss-distributions/SMBClient/blob/99da2d9a4bbe17cde3cee382ad3edc16e25f5535/kernel/smbfs/smbfs_vnops.c#L16155-L16184).
Switching APIs offers no guaranteed shortcut. These sources show possible
paths. The active path on a given mount is unknown. Even with both client
orders, elapsed times alone cannot isolate client processing, network
round trips or server work. That needs correlated request and server timings.

## What macOS settings can change

[Apple's SMB guidance](https://support.apple.com/en-ie/101918) describes
enumeration caching as the default for SMB 2 and 3. Apple documents
`dir_cache_max_cnt=0` under `[default]` in `/etc/nsmb.conf` for stale or
partial listings. Applying it requires reconnecting shares and affects other
applications using those mounts. More frequent listings may improve freshness
at the cost of extra network requests and slower repeat access.

[Apple's client manual](https://github.com/apple-oss-distributions/SMBClient/blob/99da2d9a4bbe17cde3cee382ad3edc16e25f5535/lib/smb/nsmb.conf.5#L101-L103)
also lists cache lifetime bounds (`dir_cache_min`, `dir_cache_max`) and a
limit on parallel requests to fill it (`dir_cache_async_cnt`). More concurrent
requests could increase server load. A longer lifetime could reuse stale
entries. The [Finder browsing preference](https://support.apple.com/en-me/102064)
changes how Finder handles network folder metadata. It offers no documented
way to accelerate PureViewer's first iterator call.

Leave these settings alone. Any comparison needs a reversible, isolated
environment or explicit permission, with repeat latency, network traffic and
visibility of changes by another client checked alongside the first read.
