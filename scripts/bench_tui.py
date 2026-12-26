#!/usr/bin/env python3
"""Startup time and key latency of the real binary.

Run: python3 scripts/bench_tui.py target/release/zein
"""
import os, pty, sys, time, select, struct, fcntl, termios

def run(path):
    pid, fd = pty.fork()
    if pid == 0:
        # No file name: start the menu in a folder that has files.
        if path is None:
            os.chdir(_d)
        os.execv(sys.argv[1], [sys.argv[1]] + ([path] if path else []))
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 50, 160, 0, 0))
    t0 = time.perf_counter()
    def drain(timeout):
        got = b""
        while True:
            r, _, _ = select.select([fd], [], [], timeout)
            if not r: return got
            try: d = os.read(fd, 65536)
            except OSError: return got
            if not d: return got
            got += d
            timeout = 0.02
    # The terminal setup sequence can exceed 100 bytes before the first frame.
    marker = b"Search, or type a path" if path is None else b"hello" if path == small else b"compute"
    first = b""
    while marker not in first:
        r, _, _ = select.select([fd], [], [], 5)
        if not r: raise TimeoutError("The editor did not draw the first frame.")
        chunk = os.read(fd, 65536)
        if not chunk: raise EOFError("The editor closed before the first frame.")
        first += chunk
    start = time.perf_counter() - t0
    drain(0.3)
    lat = []
    for _ in range(30):
        t = time.perf_counter()
        os.write(fd, b"a")
        select.select([fd], [], [], 2)
        os.read(fd, 65536)
        lat.append(time.perf_counter() - t)
        drain(0.02)
    os.write(fd, b"\x11\x11")
    time.sleep(0.1)
    try: os.waitpid(pid, os.WNOHANG)
    except Exception: pass
    lat.sort()
    return start, lat[len(lat)//2], lat[-1]

import tempfile
_d = tempfile.mkdtemp(prefix="zein-bench-")
# Never touch the real state of the person who runs the benchmark.
os.environ["XDG_STATE_HOME"] = _d + "/state"
os.makedirs(_d + "/state/zein", exist_ok=True)
open(_d + "/state/zein/tutorial-seen", "w").close()
big = _d + "/big.txt"
open(big, "w").write("let value = compute(a, b, c); // some code\n" * 100000)
small = _d + "/small.txt"
open(small, "w").write("hello\n")
cases = (("small file", small), ("4 MB file", big), ("start menu", None))
# Alternate the cases, so the load of the machine does not favour one of them.
runs = {name: [] for name, _ in cases}
for _ in range(15):
    for name, p in cases:
        runs[name].append(run(p))
for name, s in runs.items():
    first = sorted(x[0] for x in s)
    print(f"{name:<12} first frame best {first[0]*1000:5.1f} ms, median {first[len(first)//2]*1000:5.1f} ms   key->screen median {sorted(x[1] for x in s)[len(s)//2]*1000:5.2f} ms   worst {max(x[2] for x in s)*1000:5.2f} ms")
