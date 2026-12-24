"""Throwaway PNG writer and watcher runner. Use a fresh, private test tree."""
import contextlib
import os
from pathlib import Path
import re
import secrets
import struct
import subprocess
import sys
import time
import zlib


def png(red):
    def chunk(tag, data):
        return (struct.pack(">I", len(data)) + tag + data
                + struct.pack(">I", zlib.crc32(tag + data)))

    header = struct.pack(">IIBBBBB", 1920, 1080, 8, 2, 0, 0, 0)
    row = b"\0" + bytes((red, 150, 100)) * 1920
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(row * 1080, 0)) + chunk(b"IEND", b""))


def stamp(*args):
    print(time.time_ns() // 1000, *args, flush=True)


def save(path, data, slow=False):
    with path.open("xb") as f:
        if slow:
            for i in range(8):
                if i:
                    time.sleep(0.42 if i == 3 else 0.08)
                f.write(data[i * len(data) // 8:(i + 1) * len(data) // 8])
                f.flush()
                stamp("chunk", i)
        else:
            f.write(data)


def write(root, label):
    a, b = png(30), png(220)
    folder = root / "watched"
    direct = folder / (label + "-direct.png")
    slow = folder / (label + "-slow.png")
    temp = folder / (label + ".part")
    final = folder / (label + "-final.png")
    renamed = folder / (label + "-renamed.png")
    moved = root / (label + "-moved.png")
    for path in (direct, slow, temp, final, renamed, moved):
        if os.path.lexists(path):
            raise FileExistsError(path)

    def operation(name, action):
        stamp("begin", name)
        action()
        stamp("end", name)
        time.sleep(1.3)

    operation("direct", lambda: save(direct, a))
    operation("slow", lambda: save(slow, a, slow=True))
    operation("publish", lambda: (save(temp, a), temp.rename(final)))
    operation("overwrite", lambda: direct.write_bytes(b))
    operation("rename", lambda: direct.rename(renamed))
    operation("move-out", lambda: renamed.rename(moved))
    operation("delete", lambda: final.unlink())
    time.sleep(2.0)
    verify(root, label)


def verify(root, label):
    folder = root / "watched"
    if ((folder / (label + "-slow.png")).read_bytes() != png(30)
            or (root / (label + "-moved.png")).read_bytes() != png(220)
            or any(os.path.lexists(folder / (label + ending)) for ending in (
                "-direct.png", "-renamed.png", "-final.png", ".part"))):
        raise RuntimeError("final state mismatch")
    stamp("verified", label)


@contextlib.contextmanager
def observe(folder, label):
    with contextlib.ExitStack() as stack:
        def stop(child):
            if child.poll() is None:
                child.terminate()
            child.wait()

        for kind, binary in (("native", "./native"), ("notify", "./target/release/probe")):
            log = Path(label + "." + kind)
            out = stack.enter_context(log.open("x"))
            child = subprocess.Popen([binary, str(folder)], stdout=out)
            stack.callback(stop, child)
            for _ in range(100):
                if child.poll() is not None:
                    raise RuntimeError("watch startup failed")
                if " ready" in log.read_text():
                    break
                time.sleep(0.05)
            else:
                raise TimeoutError("watch startup timeout")
        time.sleep(0.5)
        stamp("watching", label)
        yield


if __name__ == "__main__":
    action, path, *args = sys.argv[1:]
    root = Path(path).absolute()
    marker = root / "sentinel"
    if action == "init":
        root.mkdir(mode=0o700)
        token = secrets.token_hex(16)
        with marker.open("x") as f:
            f.write(token)
        print(token)
        sys.exit()
    token, label = args
    if (not re.fullmatch("[a-z0-9-]+", label) or not re.fullmatch("[0-9a-f]{32}", token)
            or root.is_symlink() or marker.is_symlink() or marker.read_text() != token):
        raise ValueError("invalid test name or sentinel")
    folder = root / "watched"
    if action == "prepare":
        folder.mkdir(mode=0o700)
    elif folder.is_symlink() or not folder.is_dir():
        raise ValueError("missing watched directory")
    elif action == "verify":
        verify(root, label)
    elif action in ("run", "watch"):
        with observe(folder.resolve(), label):
            if action == "run":
                write(root, label)
            else:
                input()
    else:
        raise ValueError("expected init/prepare/run/watch/verify")
