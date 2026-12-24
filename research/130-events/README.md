# Throwaway watcher experiment for #130

Does a second client see the same events, and how much time can a close or
rename hint save before decoding a screenshot? See [measurements](RESULTS.md).

Run from a private copy of this folder outside the application. Use a fresh,
trusted, disposable test directory. The script writes uncompressed 1920 × 1080
PNGs, pauses 1.3 seconds between operations and keeps logs in the working
directory. Each label must be new. No gallery or desktop session is involved.

```sh
cargo build --locked --release
case "$(uname)" in
  Darwin) cc -Wall -O2 native.c -framework CoreServices -o native ;;
  Linux)  cc -Wall -O2 native.c -o native ;;
esac
root="$PWD/fixture"
token=$(python3 experiment.py init "$root")
python3 experiment.py prepare "$root" "$token" local
python3 experiment.py run "$root" "$token" local > local.writer
python3 summarize.py local.writer local
```

For SMB, build on both machines. Set `root` on each to the corresponding
path of the same new test directory. Run `init` only once, pass its token to
the other client, check its sentinel matches and use `prepare` once. In
separate terminals with local working directories, run the observer first.

```sh
python3 experiment.py watch "$root" "$token" first
```

Wait for `watching`, then use the other machine as writer and second observer.

```sh
python3 experiment.py run "$root" "$token" first > first.writer
python3 summarize.py first.writer first
```

After the writer finishes, press Enter in the first terminal and run
`python3 experiment.py verify "$root" "$token" first` there. Inspect both
`first.native` and `first.notify` on the passive client. Repeat with the roles
reversed and label `second`. Only compare timestamps within one machine.

The writer saves a direct PNG and an eight-part PNG (80 ms gaps, 420 ms after
part three), renames a temporary file into place, overwrites the direct PNG
with a new color, renames it and moves it outside the watched child, then deletes
the published file. It checks the remaining two images byte for byte and
checks the removed names. Logs use Unix microseconds, native masks in hex
and native event IDs or move cookies. The Rust probe records basenames,
translated events and both workers' attempts. Keep logs private.

Clean up only your own fixture after checking the results. Each label leaves
one slow PNG inside `watched` and one moved PNG in the parent, alongside
the shared sentinel. Some mounts create matching AppleDouble files.
