# Time to the first gallery thumbnail

On macOS SMB, the first `next()` call took **281–290 ms** on the first
access by that client in each round. It accounted for 88–90% of the time
from request submission to the first eligible image path. A separate C
program reproduced the delay in both client orders. On immediate repeat,
the Mac iterator returned in under 0.1 ms.

For [#177](https://github.com/4ndrs/pureviewer/issues/177), keep asynchronous
[discovery](../../src/discovery.rs) and the existing
[waiting message](../usage.md#thumbnail-gallery). Changing the sort or
decoder cannot shorten the wait for the filesystem's first result.

## Measurements

Each cell gives **first access / immediate repeat** in milliseconds.
Each number is one observation. For the shared folder, first and second
indicate which client ran its pair first or second after 62 seconds idle.
The second client may benefit from work the first client triggered.

### Directory discovery

The first three columns after storage measure separate intervals. The
first entry and eligible path columns measure elapsed time from request
submission. The first `next()` can return a hidden entry that discovery
then skips.

| Storage and client order | Before open | `read_dir` | First `next()` | First entry | Eligible path |
| --- | ---: | ---: | ---: | ---: | ---: |
| macOS local | 2.295 / 2.106 | 0.029 / 0.016 | 0.083 / 0.079 | 2.407 / 2.201 | 2.438 / 2.206 |
| Linux local | 0.612 / 0.617 | 0.011 / 0.012 | 0.305 / 0.304 | 0.928 / 0.933 | 0.944 / 0.944 |
| macOS SMB, first | 37.232 / 3.660 | 0.070 / 0.042 | 280.619 / 0.061 | 317.922 / 3.764 | 317.991 / 3.773 |
| Linux CIFS, second | 12.541 / 0.774 | 0.016 / 0.020 | 31.780 / 16.494 | 44.337 / 17.288 | 44.356 / 17.301 |
| Linux CIFS, first | 12.669 / 0.785 | 0.016 / 0.018 | 13.719 / 15.727 | 26.404 / 16.531 | 26.418 / 16.550 |
| macOS SMB, second | 31.444 / 3.205 | 0.043 / 0.050 | 289.825 / 0.084 | 321.312 / 3.339 | 321.376 / 3.348 |

### First thumbnail

Both columns measure elapsed time from the same request. The macOS SMB repeats
found a path within 4 ms and drew a thumbnail about 104 ms from submission.
The latter includes file access, scheduling and rendering.

| Storage and client order | Decoded | Drawn offscreen |
| --- | ---: | ---: |
| macOS local | 20.239 / 35.496 | 39.420 / 57.754 |
| Linux local | 19.506 / 19.513 | 34.408 / 34.452 |
| macOS SMB, first | 349.630 / 92.169 | 353.412 / 104.219 |
| Linux CIFS, second | 92.618 / 68.161 | 101.013 / 84.370 |
| Linux CIFS, first | 80.493 / 57.079 | 84.338 / 67.567 |
| macOS SMB, second | 376.339 / 89.884 | 385.187 / 103.646 |

### Native comparison

A separate C process timed `opendir` and then `readdir` through the first
entry other than `.` and `..`. It stopped before checking eligibility.
It opened the path directly, so its open interval can include work that
PureViewer does during folder recognition before calling `read_dir`.

| Storage and client order | `opendir` | First read |
| --- | ---: | ---: |
| macOS local | 0.025 / 0.014 | 0.092 / 0.078 |
| Linux local | 0.012 / 0.009 | 0.286 / 0.264 |
| macOS SMB, first | 28.059 / 3.965 | 281.911 / 0.039 |
| Linux CIFS, second | 11.586 / 0.023 | 14.660 / 13.987 |
| Linux CIFS, first | 11.975 / 0.015 | 14.501 / 13.940 |
| macOS SMB, second | 28.178 / 4.149 | 286.940 / 0.040 |

## Method and limits

- Each flat directory had 2,048 numbered copies of the same 937-byte,
  320 × 240 PNG. Both clients saw all 2,048 images on the share. The Mac
  listing also contained 2,048 hidden AppleDouble sidecars (`._` prefix).
  PureViewer skips hidden names after enumeration. The shared and local
  directories therefore differed in enumeration workload.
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
  over 1,000 nontransparent pixel writes. The offscreen timing includes frame
  scheduling and this draw. Native GPU presentation and display latency remain
  unmeasured.
- Left each local control idle for at least 60 seconds, using separate
  directories for native and app probes. On the same shared directory,
  ran two rounds per probe, reversing client order in the second round.
  Each round began with 62 seconds without probe access. No cache flushes,
  remounts or settings changes. Idle time does not establish a cache miss.

## Interpreting the network results

The Linux CIFS iterator took 14–32 ms on first access and 16–17 ms on
repeat. The large first-read delay on macOS persisted even when Linux went
first. The Mac repeat improvement is consistent with caching. Neither the
cache layer nor the reason for the client difference is established by
these four rounds. The C results show that the delay can occur without
PureViewer. Separating client enumeration work from network round trips
and server processing would require correlated request and server timings.

Apple's published SMB client can use the same enumeration
routine for [directory reads](https://github.com/apple-oss-distributions/SMBClient/blob/99da2d9a4bbe17cde3cee382ad3edc16e25f5535/kernel/smbfs/smbfs_vnops.c#L9571-L9585)
and [bulk attribute reads](https://github.com/apple-oss-distributions/SMBClient/blob/99da2d9a4bbe17cde3cee382ad3edc16e25f5535/kernel/smbfs/smbfs_vnops.c#L16155-L16184).
Switching APIs offers no guaranteed shortcut. The active code path on
the tested mount is unknown.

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
