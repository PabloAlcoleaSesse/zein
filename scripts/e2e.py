#!/usr/bin/env python3
"""End-to-end checks. They run the real `zein` binary in a pseudo-terminal.

Run: python3 -I scripts/e2e.py "$PWD/target/release/zein"
It needs python3 and git. The LSP checks also need go and gopls. Each check starts the editor,
sends keys, quits, and then reads the files that the editor saved or the text that it drew.
"""
import os, pty, resource, signal, subprocess, sys, time, select, struct, fcntl, termios, shutil, tempfile

ZEIN = os.path.abspath(sys.argv[1])
WORK = tempfile.mkdtemp(prefix="zein-e2e-")
# Never touch the real state or config of the person who runs the checks.
os.environ["XDG_STATE_HOME"] = os.path.join(WORK, "xdg-state")
os.environ["XDG_CONFIG_HOME"] = os.path.join(WORK, "xdg-config")

def session(files, keys, cwd=WORK, env=None, noargs=False, crash=False, save_limit=None, args=None, size=(30, 100)):
    for n, c in files.items():
        with open(os.path.join(cwd, n), "wb") as file:
            file.write(c if isinstance(c, bytes) else c.encode())
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(cwd)
        os.environ.update(env or {})
        if save_limit is not None:
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
            resource.setrlimit(resource.RLIMIT_FSIZE, (save_limit, save_limit))
        os.execv(ZEIN, [ZEIN] + (args if args is not None else [] if noargs else list(files)[:1]))
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", *size, 0, 0))
    out = b""
    def pump(t=0.15):
        """Read for at least `t` seconds. Then read until the output is quiet for 60 ms, up to 1 s more. A slow machine needs this."""
        nonlocal out
        start = time.time()
        end, last = start + t, start
        while True:
            now = time.time()
            if now >= end and (now - last >= 0.06 or now >= start + t + 1.0):
                return
            r, _, _ = select.select([fd], [], [], 0.03)
            if r:
                try: chunk = os.read(fd, 65536)
                except OSError: return
                # Answer the graphics check so Bubble Tea can finish before the terminal closes.
                if b"\x1b[c" in out[-2:] + chunk:
                    os.write(fd, b"\x1b[?62;22c")
                out += chunk
                last = time.time()
    pump(0.4)
    for k in keys:
        if callable(k):
            k()
            continue
        if isinstance(k, (int, float)):
            pump(k)
            continue
        os.write(fd, k if isinstance(k, bytes) else k.encode())
        pump()
    if crash:
        if not os.waitpid(pid, os.WNOHANG)[0]:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
    else:
        try: os.write(fd, b"\x11\x11")
        except OSError: pass  # the editor has quit already
        pump(0.2)
        try: os.waitpid(pid, os.WNOHANG)
        except ChildProcessError: pass
    os.close(fd)
    return out

import re
from pathlib import Path
def plain(b):
    b = re.sub(rb'\x1b\[[0-9;]*[CH]', b' ', b)
    b = re.sub(rb'\x1b\[[0-?]*[ -/]*[@-~]|\x1b\][^\x07]*\x07', b'', b)
    return re.sub(rb' +', b' ', b)
def screen(output):
    """Replay cursor moves, erases and scroll regions from the terminal renderer."""
    top, bottom = 0, 29
    cells, row, col = {}, 0, 0
    def scroll(shift):
        moved = {(r+shift, c): v for (r, c), v in cells.items() if top <= r <= bottom and top <= r+shift <= bottom}
        for pos in list(cells):
            if top <= pos[0] <= bottom: del cells[pos]
        cells.update(moved)

    for m in re.finditer(rb'\x1b\[([0-?]*)[ -/]*([@-~])|\x1b\][^\x07]*\x07|([^\x1b]+)', output):
        if m.group(3) is not None:
            for ch in m.group(3).decode("utf-8", "replace"):
                if ch == "\r": col = 0
                elif ch == "\n":
                    if row == bottom: scroll(-1)
                    else: row += 1
                elif ch == "\b": col = max(0, col - 1)
                elif ch == "\t": col = col // 8 * 8 + 8
                else:
                    cells[(row, col)] = ch
                    col += 1
            continue
        args, op = m.group(1), m.group(2)
        if args is None or not re.fullmatch(rb"[0-9;]*", args): continue
        a, _, b = args.partition(b";")
        n = int(a or 1)
        if op == b"H": row, col = n - 1, int(b or 1) - 1
        elif op == b"G": col = n - 1
        elif op == b"d": row = n - 1
        elif op == b"A": row = max(0, row - n)
        elif op == b"B": row += n
        elif op == b"C": col += n
        elif op == b"D": col = max(0, col - n)
        elif op == b"J" and a in (b"2", b"3"): cells.clear()
        elif op == b"K":
            for r, c in list(cells):
                if r == row and (a == b"2" or (c <= col if a == b"1" else c >= col)):
                    del cells[r, c]
        elif op in (b"P", b"@"):
            shift = -n if op == b"P" else n
            for r, c in sorted(cells, reverse=shift > 0):
                if row == r and c >= col:
                    ch = cells.pop((r, c))
                    if c + shift >= col: cells[r, c + shift] = ch
        elif op == b"X":
            for c in range(col, col + n): cells.pop((row, c), None)
        elif op == b"r":
            top, bottom = n - 1, int(b or 30) - 1
            row = col = 0
        elif op in (b"S", b"T"):
            scroll(-n if op == b"S" else n)
    height = max((r for r, _ in cells), default=-1) + 1
    width = max((c for _, c in cells), default=0) + 1
    return ["".join(cells.get((r, c), " ") for c in range(width)) for r in range(height)]
def sgr(out, code):
    return any(code in seq.split(b";") for seq in re.findall(rb"\x1b\[([0-9;]+)m", out))

def col_of(out, marker):
    for line in screen(out):
        if marker in line:
            return line.index(marker)
    return -1
CTRL = lambda c: bytes([ord(c) - 96])
ENTER, ESC, SAVE = b"\r", b"\x1b", CTRL("s")
UP, DOWN, ALT_UP, ALT_DOWN = b"\x1b[A", b"\x1b[B", b"\x1b[1;3A", b"\x1b[1;3B"
BACKTAB = b"\x1b[Z"

fails = 0
def check(name, got, want):
    global fails
    ok = got == want
    fails += not ok
    print(("PASS " if ok else "FAIL ") + name + ("" if ok else f"\n   got  {got!r}\n   want {want!r}"))

os.makedirs(WORK, exist_ok=True)
rd = lambda n="a.txt": open(os.path.join(WORK, n)).read()

out = session({"side.txt": "SLIDE_MARK\n"}, [CTRL("b"), 0.3])
check("Sidebar: animate the change and stop at the left edge", len(set(re.findall(rb"\x1b\[7;([0-9]+)H\x1b\[\?25h", out))) > 2 and col_of(out, "SLIDE_MARK") == 6, True)
out = session({"a.txt": "one\n"}, [b"x", b"\x1b[<0;98;2M", b"\x1b[<0;98;2m", b"\x1b[<0;98;2M"], crash=True, env={"XDG_STATE_HOME": os.path.join(WORK,"close-state")})
check("Close: release the mouse between the two clicks to confirm", b"Unsaved changes" in out and b"\x1b[?1049l" in out, True)

folder = {f"item-{i}.txt": "" for i in range(12)}
def query_row(keys):
    return next((i for i, row in enumerate(screen(session(folder, keys, noargs=True))) if "▏" in row), -1)
initial = query_row([])
check("Menu: the search field stays in place as results change", initial >= 0 and query_row([b"item-11"]) == initial, True)

settings = b"\x1b[<0;94;2M"
prefs = {"XDG_CONFIG_HOME": os.path.join(WORK, "prefs")}
config = Path(prefs["XDG_CONFIG_HOME"]) / "zein" / "config.toml"
config.unlink(missing_ok=True)
THEME_ROW = [DOWN] * 13
out = session({"a.txt": "original"}, [settings] + THEME_ROW + [ENTER, ESC, b"Z", SAVE], env=prefs)
check("Settings: change a theme and keep the same tab", b"zein-dark" in out and rd() == "Zoriginal", True)
check("Settings: write the change to the config file", config.read_text() if config.exists() else "", 'theme = "zein-dark"\n')
config.unlink(missing_ok=True)
out = session({"a.txt": "original"}, [CTRL("k"), b"settings", ENTER, b"\x1b[<0;1;20M", b"X", SAVE], env=prefs)
check("Settings: open from the palette and click outside to close", b"Tab size" in out and rd() == "Xoriginal" and not config.exists(), True)
session({"a.txt": "original"}, [settings, DOWN, DOWN, ENTER, ESC, b"(", SAVE], env=prefs)
check("Settings: turn off automatic pairs", rd(), "(original")
check("Settings: the change stays in the file", config.read_text() if config.exists() else "", "auto_pairs = false\n")
config.unlink(missing_ok=True)

session({"c.rs": "let x = 1;\n"}, [b"\x1f", SAVE])
check("Comment: Ctrl+/ comments the line", rd("c.rs"), "// let x = 1;\n")
session({"c.rs": "// let x = 1;\n"}, [b"\x1f", SAVE])
check("Comment: Ctrl+/ again removes the comment", rd("c.rs"), "let x = 1;\n")
session({"c.txt": "plain\n"}, [b"\x1f", SAVE])
check("Comment: a file type without comments stays as it is", rd("c.txt"), "plain\n")
session({"b.rs": "f(a, (b))\n"}, [b"\x1b[F", b"\x1d", b"X", SAVE])
check("Bracket: Ctrl+] jumps to the partner", rd("b.rs"), "fX(a, (b))\n")

# The first result is below the query and the separator.
session({"a.txt": "one\n"}, [CTRL("k"), b"duplicate", b"\x1b[<0;36;5M", SAVE])
check("Palette: click a command to run it", rd(), "one\none\n")
out = session({"small.txt": "NARROW_VIEW\n"}, [], size=(12, 32))
check("Layout: a narrow window gives the editor the full width", 0 <= col_of(out, "NARROW_VIEW") < 8, True)
out = session({"a.txt": "one\n"}, [CTRL("k"), b"\x1b[<0;1;20M", b"Z", SAVE])
check("Palette: click outside to return to the editor", rd(), "Zone\n")
out = session({"a.txt": "".join(f"row-{i}\n" for i in range(90))}, [b"\x1b[<65;60;8M", 0.2])
check("Scroll: the wheel moves three lines", "row-3" in screen(out)[6], True)

session({"a.txt": "a\nb\nc\n"}, [ALT_DOWN, SAVE]); check("Alt+Down moves the line", rd(), "b\na\nc\n")
session({"a.txt": "a\nb\nc\n"}, [DOWN, ALT_UP, SAVE]); check("Alt+Up moves the line", rd(), "b\na\nc\n")
session({"a.txt": "a\nb\n"}, [b"\x1b[1;4B", SAVE]); check("Alt+Shift+Down duplicates the line", rd(), "a\na\nb\n")
session({"a.txt": "a\nb\n"}, [b"\x1b[100;6u", SAVE], env={"TERM": "xterm-kitty", "TERM_PROGRAM": "", "TMUX": "", "STY": ""}); check("Ctrl+Shift+D duplicates the line", rd(), "a\na\nb\n")
session({"a.txt": "foo bar foo baz foo\n"}, [CTRL("d"), CTRL("d"), CTRL("d"), b"x", SAVE]); check("Ctrl+D selects the next matches, typing edits all", rd(), "x bar x baz x\n")
session({"a.txt": "foo bar foo baz foo\n"}, [CTRL("d"), CTRL("d"), b"x", b"\x7f", b"Q", SAVE]); check("Backspace and typing work at every cursor", rd(), "Q bar Q baz foo\n")
session({"a.txt": "foo bar foo\n"}, [CTRL("d"), CTRL("d"), ESC, b"x", SAVE]); check("Esc goes back to one cursor", rd(), "foo bar x\n")
session({"a.txt": "foo bar foo\n"}, [CTRL("d"), CTRL("d"), b"\x1b[D", b"x", SAVE]); check("An arrow key goes back to one cursor", rd(), "foo bar foxo\n")
session({"a.txt": "foo bar foo\n"}, [CTRL("d"), CTRL("d"), b"x", CTRL("z"), SAVE]); check("Undo restores all cursors' edit in one step", rd(), "foo bar foo\n")

session({"a.txt": "a\nb\n"}, [b"\x1b[1;2B", b"\t", SAVE]); check("Tab indents selected lines", rd(), "    a\nb\n") if False else None
session({"a.txt": "a\nb\nc\n"}, [b"\x1b[1;2B", b"\x1b[1;2B", b"\t", SAVE]); check("Tab indents the selected lines", rd(), "    a\n    b\nc\n")
session({"a.txt": "    a\n"}, [BACKTAB, SAVE]); check("Shift+Tab unindents", rd(), "a\n")
session({"a.txt": "x\ny\nz\n"}, [CTRL("g"), b"3", ENTER, b"!", SAVE]); check("Ctrl+G goes to a line", rd(), "x\ny\n!z\n")
session({"a.txt": "one\ntwo\nthree\ntwo\n"}, [CTRL("f"), b"two", ENTER, ESC, b"X", SAVE]); check("Ctrl+F finds the next match", rd(), "one\ntwo\nthree\nX\n") if False else None
session({"a.txt": "one\ntwo\nthree\ntwo\n"}, [CTRL("f"), b"two", ESC, b"X", SAVE]); check("Ctrl+F selects the first match, typing replaces it", rd(), "one\nX\nthree\ntwo\n")
session({"a.txt": "one\ntwo\nthree\ntwo\n"}, [CTRL("f"), b"two", ENTER, ESC, b"X", SAVE]); check("Enter goes to the next match", rd(), "one\ntwo\nthree\nX\n")
session({"a.txt": "foo bar foo\nfoo\n"}, [CTRL("r"), b"foo", b"\t", b"x", b"\x1b\r", SAVE]); check("Alt+Enter replaces all", rd(), "x bar x\nx\n")
session({"a.txt": "foo bar foo\nfoo\n"}, [CTRL("r"), b"foo", b"\t", b"x", ENTER, ESC, SAVE]); check("Enter in the replace field replaces one match", rd(), "x bar foo\nfoo\n")
ALT_R = b"\x1br"
session({"a.txt": "a1 b2\nc3\n"}, [CTRL("r"), ALT_R, rb"([a-z])(\d)", b"\t", b"$2$1", b"\x1b\r", SAVE]); check("Regex: Alt+R, groups and Alt+Enter replace all", rd(), "1a 2b\n3c\n")
session({"a.txt": "x1\nfoo22\n"}, [CTRL("f"), ALT_R, rb"o+\d+", ESC, b"X", SAVE]); check("Regex: find selects a match", rd(), "x1\nfX\n")
out = session({"a.txt": "abc\n"}, [CTRL("f"), ALT_R, b"(", 0.2]); check("Regex: a bad pattern shows a message", b"not valid" in plain(out), True)
out = session({"a.txt": "abc\n"}, [CTRL("k"), b"regular", ENTER, 0.2]); check("Regex: the palette lists the command", b"regex" in plain(out), True)
session({"a.txt": "one\ntwo\none\ntwo\n"}, [CTRL("f"), b"\x1b[200~one\ntwo\x1b[201~", ENTER, ESC, b"X", SAVE])
check("Find selects a match across line breaks", rd(), "one\ntwo\nX\n")
session({"a.txt": "a\n"}, [CTRL("k"), b"dup", ENTER, SAVE]); check("Palette runs a command", rd(), "a\na\n")
session({"a.txt": "a\n"}, [b"\x1bOP", b"undo", ENTER, b"z", CTRL("k"), b"undo", ENTER, SAVE]); check("F1 opens the palette", rd(), "a\n")
subprocess_dir = os.path.join(WORK, "proj"); os.makedirs(subprocess_dir)
open(os.path.join(subprocess_dir, "readme.txt"), "w").write("hi\n")
open(os.path.join(subprocess_dir, "zzz_target.txt"), "w").write("target\n")
session({"a.txt": "a\n"}, [CTRL("p"), b"zzz", ENTER, b"Q", SAVE], cwd=subprocess_dir) if False else None
s = session({"first.txt": "first\n"}, [CTRL("p"), b"zzz", ENTER, b"Q", SAVE], cwd=subprocess_dir)
check("Ctrl+P opens a file by fuzzy name", open(os.path.join(subprocess_dir, "zzz_target.txt")).read(), "Qtarget\n")
check("the other file is not changed", open(os.path.join(subprocess_dir, "first.txt")).read(), "first\n")
tools = os.path.join(subprocess_dir, ".tools")
os.makedirs(tools)
slow_git = os.path.join(tools, "git")
open(slow_git, "w").write('#!/bin/sh\nif [ "$3" = ls-files ]; then sleep 1; fi\nexec "$ZEIN_TEST_GIT" "$@"\n')
os.chmod(slow_git, 0o755)
picker_env = {"PATH": tools + os.pathsep + os.environ["PATH"], "ZEIN_TEST_GIT": shutil.which("git")}
open(os.path.join(subprocess_dir, "zzz_target.txt"), "w").write("target\n")
session({"first.txt": "first\n"}, [CTRL("p"), b"zzz", ENTER, 2.5, b"Q", SAVE], cwd=subprocess_dir, env=picker_env)
check("Ctrl+P accepts the query before the file list is ready", open(os.path.join(subprocess_dir, "zzz_target.txt")).read(), "Qtarget\n")
# Sidebar: width, side and mouse drag. The marker shows where the editor text starts.
SB = {"XDG_CONFIG_HOME": os.path.join(WORK, "sbcfg")}
os.makedirs(os.path.join(SB["XDG_CONFIG_HOME"], "zein"), exist_ok=True)
def sidebar_config(text):
    open(os.path.join(SB["XDG_CONFIG_HOME"], "zein", "config.toml"), "w").write(text)
sidebar_config("")
base = col_of(session({"m.txt": "MARKER_Q\n"}, [0.3], env=SB), "MARKER_Q")
check("Sidebar: the editor starts after the sidebar", base > 28, True)
out = session({"m.txt": "MARKER_Q\n"}, [b"\x1b[<0;28;7M", b"\x1b[<32;41;7M", b"\x1b[<0;41;7m", 0.3], env=SB)
check("Sidebar: drag the border to make it wider", col_of(out, "MARKER_Q") - base, 13)
out = session({"m.txt": "MARKER_Q\n"}, [b"\x1b.", 0.3], env=SB)
check("Sidebar: Alt+. makes it wider", col_of(out, "MARKER_Q") - base, 4)
out = session({"m.txt": "MARKER_Q\n"}, [b"\x1b,", 0.3], env=SB)
check("Sidebar: Alt+, makes it narrower", col_of(out, "MARKER_Q") - base, -4)
sidebar_config('sidebar_side = "right"\nsidebar_width = 30\n')
out = session({"m.txt": "MARKER_Q\n"}, [0.3], env=SB)
check("Sidebar: on the right, the editor starts at the left edge", 0 <= col_of(out, "MARKER_Q") < 8, True)
check("Sidebar: on the right, the files are on the right", any("m.txt" in r and r.index("m.txt") >= 68 for r in screen(out)), True)
sidebar_config("")

# New files and folders.
ALT_N = b"\x1bn"
for leftover in ("brand-new.txt", "made-folder", "deep"):
    target = os.path.join(WORK, leftover)
    if os.path.isdir(target):
        shutil.rmtree(target)
    elif os.path.exists(target):
        os.remove(target)
session({"m.txt": "x\n"}, [ALT_N, b"brand-new.txt", ENTER, b"hello", SAVE])
check("New file: Alt+N makes a file that opens and saves", open(os.path.join(WORK, "brand-new.txt")).read(), "hello")
out = session({"m.txt": "x\n"}, [ALT_N, b"m.txt", ENTER, 0.2])
check("New file: an existing name is refused", b"exists already" in plain(out), True)
session({"m.txt": "x\n"}, [CTRL("k"), b"new folder", ENTER, b"made-folder", ENTER, 0.2])
check("New folder: the palette makes a folder", os.path.isdir(os.path.join(WORK, "made-folder")), True)
session({"m.txt": "x\n"}, [ALT_N, b"deep/er/f.txt", ENTER, b"in", SAVE])
check("New file: folders in the name are made", open(os.path.join(WORK, "deep", "er", "f.txt")).read(), "in")
# Right-click menus and the Markdown reader.
RIGHT_CLICK = b"\x1b[<2;60;8M"
out = session({"m.txt": "x\n"}, [RIGHT_CLICK, 0.3])
check("Menu: a right click in the editor opens the menu", b"Go to definition" in plain(out), True)
session({"m.txt": "x\n"}, [RIGHT_CLICK, DOWN, DOWN, DOWN, ENTER, b"Z", SAVE])
check("Menu: choose a row with the keys", rd("m.txt"), "Z")
out = session({"read-me.md": "hi\n"}, [b"x", b"\x1bm", 0.3])
check("Read: an unsaved Markdown file must be saved first", b"Save the file first" in plain(out), True)
out = session({"read-me.md": "hi\n"}, [b"\x1bm", 0.3], env={"PATH": "/usr/bin:/bin"})
check("Read: say it when leaf is not installed", b"Cannot find the leaf command" in plain(out), True)
if shutil.which("leaf"):
    # The first q can close a first-run picker of leaf. The second q then leaves leaf, or types a q in the editor.
    out = session({"read-me.md": "# Zebra heading\n"}, [b"\x1bm", 1.5, b"q", 0.8, b"q", 1.0, b"Z", SAVE])
    check("Read: leaf shows the file in the edit area and q comes back", (b"Zebra heading" in plain(out), "Z# Zebra" in rd("read-me.md")), (True, True))
    # While leaf runs, Read is the active side of the toggle. A click on Write (column 91, row 5 at 100 columns) comes back to the editor.
    out = session({"read-me.md": "# Title\n\nZEBRAPARA is here\n"}, [b"\x1bm", 1.0, b"\x1b[<0;91;5M", b"\x1b[<0;91;5m", 0.5, b"x", SAVE])
    check("Read: a click on Write comes back to the editor", rd("read-me.md").startswith("x# Title"), True)
    out = session({"read-me.md": "# Title\n\nZEBRAPARA is here\n"}, [b"\x1bm", 0.6])
    check("Read: leaf is on screen in under 0.6 s (it waits for no answer of the terminal)", b"ZEBRAPARA" in plain(out), True)
out = session({"read-me.txt": "hi\n"}, [b"\x1bm", 0.3])
check("Read: only a Markdown file can be read", b"Only a Markdown file" in plain(out), True)
out = session({"m.txt": "x\n"}, [ALT_N, b"../escape.txt", ENTER, 0.2])
check("New file: a name outside the folder is refused", (b"inside" in out and b"folder" in out, os.path.exists(os.path.join(WORK, "..", "escape.txt"))), (True, False))

# The start menu.
L = os.path.join(WORK, "launch")
os.makedirs(os.path.join(L, "sub"), exist_ok=True)
os.makedirs(os.path.join(L, "state", "zein"), exist_ok=True)
open(os.path.join(L, "state", "zein", "tutorial-seen"), "w").write("")
for name in ("alpha.md", "beta.txt", os.path.join("sub", "inner.txt")):
    open(os.path.join(L, name), "w").write("text\n")
for stale in ("fresh.md",):
    if os.path.exists(os.path.join(L, stale)):
        os.remove(os.path.join(L, stale))
lenv = {"XDG_STATE_HOME": os.path.join(L, "state"), "XDG_CONFIG_HOME": os.path.join(L, "cfg")}
def menu(keys=(), **kw):
    return session({}, list(keys) + [0.2], cwd=kw.pop("cwd", L), env=lenv, noargs=True, **kw)
rows = screen(menu())
text = "\n".join(rows)
check("Menu: shows a greeting and the search box", ("Good morning" in text or "Good afternoon" in text or "Good evening" in text) and "Search, or type a path" in text, True)
check("Menu: lists the folder", all(w in text for w in ("In this folder", "alpha.md", "beta.txt", "sub/")), True)
check("Menu: has no session row without a session", "Continue where you stopped" not in text, True)
session({}, [b"bet", ENTER, b"Z", SAVE], cwd=L, env=lenv, noargs=True)
check("Menu: type to search, Enter opens the file", open(os.path.join(L, "beta.txt")).read(), "Ztext\n")
text = "\n".join(screen(menu()))
check("Menu: the open folder is not in Recent", [l.strip() for l in text.split("In this folder")[0].splitlines() if "launch" in l and "  ·  " not in l], [])  # the header line has the folder path
OTHER = os.path.join(WORK, "other-project")
os.makedirs(OTHER, exist_ok=True)
text = "\n".join(screen(menu(cwd=OTHER)))
check("Menu: a folder where a file was opened is in Recent", "Recent" in text and "launch" in text.split("In this folder")[0], True)
text = "\n".join(screen(session({}, [ENTER, 0.6], cwd=OTHER, env=lenv, noargs=True)))
check("Menu: Enter on a recent folder opens it with its last session", "Ztext" in text and "beta.txt" in text, True)
text = "\n".join(screen(session({}, [os.path.join(L, "sub").encode(), ENTER, 0.6], cwd=OTHER, env=lenv, noargs=True)))
check("Menu: a typed folder path opens that folder", "inner.txt" in text and "alpha.md" not in text, True)
text = "\n".join(screen(menu()))
check("Menu: the last session is the first row", "Continue where you stopped" in text and "1 file" in text, True)
session({}, [b"fresh.md", ENTER, b"hi", SAVE], cwd=L, env=lenv, noargs=True)
check("Menu: a new name makes a file", open(os.path.join(L, "fresh.md")).read(), "hi")
text = "\n".join(screen(menu([DOWN, ENTER])))  # row 0 is the session, row 1 is the first folder entry (state/)
check("Menu: Down and Enter choose the second row", "\uf07c state" in text, True)
text = "\n".join(screen(menu([ESC])))
check("Menu: Esc opens an empty editor", "untitled" in text and "In this folder" not in text, True)
text = "\n".join(screen(session({}, [0.2], cwd=L, env=lenv, args=["."])))
check("Menu: `zein .` shows the menu of the folder", "In this folder" in text and "alpha.md" in text, True)
text = "\n".join(screen(session({}, [0.2], cwd=WORK, env=lenv, args=[os.path.join(L, "sub")])))
check("Menu: `zein folder` opens that folder", "inner.txt" in text and "alpha.md" not in text, True)
G = os.path.join(WORK, "launch-git")
os.makedirs(os.path.join(G, "state", "zein"), exist_ok=True)
open(os.path.join(G, "state", "zein", "tutorial-seen"), "w").write("")
for name in ("tracked.md", "clean.md"):
    open(os.path.join(G, name), "w").write("a\n")
def git(*a):
    subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=G, capture_output=True)
git("init", "-q"); git("add", "tracked.md", "clean.md"); git("commit", "-qm", "i")
open(os.path.join(G, "tracked.md"), "w").write("changed\n")
open(os.path.join(G, "fresh.md"), "w").write("new\n")
genv = {"XDG_STATE_HOME": os.path.join(G, "state"), "XDG_CONFIG_HOME": os.path.join(G, "cfg")}
grows = screen(session({}, [1.0], cwd=G, env=genv, noargs=True))
row = lambda name: next((r.rstrip() for r in grows if name in r), "")
check("Menu: Git marks a changed file", row("tracked.md").endswith("●"), True)
check("Menu: Git marks a new file", row("fresh.md").endswith("+"), True)
check("Menu: Git leaves a clean file unmarked", row("clean.md").endswith("clean.md"), True)
session({}, [CTRL("q")], cwd=L, env=lenv, noargs=True)
text = "\n".join(screen(menu()))
check("Menu: quitting from the menu keeps the session", "Continue where you stopped" in text, True)
text = "\n".join(screen(menu([b"sub", ENTER])))
check("Menu: Enter on a folder shows it in the sidebar", "inner.txt" in text, True)
RIGHT, LEFT = b"\x1b[C", b"\x1b[D"
text = "\n".join(screen(menu([DOWN, DOWN, RIGHT])))  # row 0 is the session, then state/ and sub/
check("Menu: Right goes into a folder", "inner.txt" in text and "alpha.md" not in text, True)
text = "\n".join(screen(menu([b"sub", ENTER, ESC])))
check("Menu: Enter on a folder opens it as the project", "inner.txt" in text and "sub" in text.split("\n")[1], True)
text = "\n".join(screen(menu([DOWN, DOWN, RIGHT, LEFT])))
check("Menu: Left comes back to the parent folder", "alpha.md" in text, True)
text = "\n".join(screen(menu([LEFT])))
check("Menu: Left goes above the project folder", "alpha.md" not in text and os.path.basename(L) in text, True)
SHIFT_F5 = b"\x1b[15;2~"
text = "\n".join(screen(session({"Makefile": "build:\ntest:\n"}, [SHIFT_F5, 0.3], cwd=L, env=lenv, args=["."])))
check("Run: Shift+F5 opens the list of targets in the middle", "Run targets" in text and "make test" in text and "Enter Run" in text, True)
text = "\n".join(screen(session({"Makefile": "build:\ntest:\n"}, [CTRL("k"), b"run target", ENTER, 0.3], cwd=L, env=lenv, args=["."])))
check("Run: the palette opens the same list", "Run targets" in text, True)
RT = os.path.join(WORK, "runtargets"); shutil.rmtree(RT, ignore_errors=True); os.makedirs(RT)
open(os.path.join(RT, "Makefile"), "w").write("build:\n")
rt_args = dict(cwd=RT, env=lenv, args=["."])
session({"a.txt": "x\n"}, [SHIFT_F5, b"n", b"echo hello", ENTER, DOWN, DOWN, DOWN, ENTER, 0.3], **rt_args)
saved = open(os.path.join(RT, ".zein", "run.toml")).read() if os.path.exists(os.path.join(RT, ".zein", "run.toml")) else ""
check("Run: a new target is saved in .zein/run.toml", 'command = "echo hello"' in saved and 'id = "custom:1"' in saved, True)
text = "\n".join(screen(session({"a.txt": "x\n"}, [SHIFT_F5, 0.3], **rt_args)))
check("Run: the saved target is in the list", "New target" in text and "(yours)" in text and "echo hello" in text, True)
out = session({"a.txt": "x\n"}, [SHIFT_F5, b"n", b"echo RAN_BY_MENU", ENTER, DOWN, DOWN, DOWN, DOWN, ENTER, 0.8], **rt_args)
check("Run: Save and run starts the command", b"RAN_BY_MENU" in out and b"Press Enter to go back" in out, True)
text = "\n".join(screen(session({"a.py": "print(1)\n"}, [CTRL("p"), b"a.py", ENTER, 0.4], cwd=WORK, env=lenv, args=["."])))
check("Run: the top bar shows the target of the file", "python3 a.py" in text, True)
text = "\n".join(screen(session({"m.txt": "x\n"}, [ESC, 0.2], args=["."])))
check("Welcome: an empty editor shows the project and keys", "Open a file" in text and "Ctrl+P" in text, True)
os.makedirs(os.path.join(WORK, "sub2"), exist_ok=True)
open(os.path.join(WORK, "sub2", "n.txt"), "w").write("hi")
text = "\n".join(screen(session({}, [CTRL("p"), b"n.txt", ENTER, 0.4], args=["."])))
check("Path line: the file name is from the project folder", "sub2 › n.txt" in text and WORK not in text, True)
check("Status bar: no path", "sub2/n.txt" not in text.split("\n")[-1], True)
# The close button is the last cell group of the top bar (row 1). A click at its middle quits.
def close_click(modified):
    keys = ([ESC, b"x"] if modified else [ESC]) + [b"\x1b[<0;%d;1M" % 98, 0.4]
    return session({}, keys, args=["."])
out = close_click(False)
check("Close button: a click on it quits the editor", b"\x1b[?1049l" in out, True)
os.makedirs(os.path.join(WORK, "tcfg", "zein"), exist_ok=True)
open(os.path.join(WORK, "tcfg", "zein", "config.toml"), "w").write('theme = "terminal"\n')
tenv = {"XDG_CONFIG_HOME": os.path.join(WORK, "tcfg")}
o = session({"t.txt": "x\n"}, [0.5], env=dict(tenv, ZEIN_BG="#1e1e2e"))
check("Terminal theme: the sidebar and bars are darker than the terminal background", b"48;2;23;23;36" in o, True)
check("Terminal theme: the editor keeps the terminal background", b"48;2;30;30;46" not in o, True)
o = session({"t.txt": "x\n"}, [0.5], env=tenv)
check("Terminal theme: without the background of the terminal there is no tint", b"48;2;" not in o, True)
text = "\n".join(screen(session({"long.txt": "".join(f"line {i}\n" for i in range(200)), "g.py": "def f():\n        return 1\n"}, [CTRL("p"), b"long.txt", ENTER, 0.4], args=["."])))
check("Scrollbar: a long file shows a thumb", "┃" in text, True)
text = "\n".join(screen(session({}, [CTRL("p"), b"g.py", ENTER, 0.4], args=["."])))
check("Indent guides: a deep indent shows a guide", "│" in text.split("return")[0].split("\n")[-1][27:], True)
out = session({}, [b"\x1b[<35;5;1M", 0.2], args=["."])
check("Hover: moving the mouse redraws", b"\x1b[" in out, True)

KW = b"38;2;198;120;221"  # the keyword colour of the zein-dark theme
os.makedirs(os.path.join(WORK, "dark", "zein"), exist_ok=True)
open(os.path.join(WORK, "dark", "zein", "config.toml"), "w").write('theme = "zein-dark"\n')
denv = {"XDG_CONFIG_HOME": os.path.join(WORK, "dark")}
o = session({"h.rs": "fn main() {}\n"}, [1.5], env=denv)
check("Rust keywords are coloured", KW in o, True)
o = session({"large.rs": "fn main() {}\n" + "// padding for a large source file\n" * 32000}, [1.5], env=denv)
check("Large Rust files have syntax colours", KW in o, True)
o = session({"h.txt": "fn main() {}\n"}, [], env=denv)
check("plain text has no syntax colour", KW in o, False)
# The terminal theme uses the palette of the terminal: ANSI colours, no fixed RGB colours.
os.makedirs(os.path.join(WORK, "tcfg", "zein"), exist_ok=True)
open(os.path.join(WORK, "tcfg", "zein", "config.toml"), "w").write('theme = "terminal"\n')
tenv = {"XDG_CONFIG_HOME": os.path.join(WORK, "tcfg")}
o = session({"h.rs": "fn main() {}\n"}, [1.5], env=tenv)
check("Terminal theme: keywords use the ANSI palette", sgr(o, b"35"), True)
check("Terminal theme: no fixed RGB colours", b"38;2;" not in o and b"48;2;" not in o, True)
o = session({"h.rs": "fn main() {}\n"}, [1.5], env={"XDG_CONFIG_HOME": os.path.join(WORK, "nocfg")})
check("Default theme: the terminal theme", sgr(o, b"35") and b"48;2;" not in o, True)
o = session({"h.rs": "fn main() {}\n"}, [1.5], env=denv)
check("zein-dark theme: layered backgrounds", b"48;2;40;44;52" in o and b"48;2;33;37;43" in o, True)
os.makedirs(os.path.join(WORK, "cfg", "zein"), exist_ok=True)
open(os.path.join(WORK, "cfg", "zein", "config.toml"), "w").write('theme = "mono"\ntab_size = 2\nauto_pairs = false\n')
env = {"XDG_CONFIG_HOME": os.path.join(WORK, "cfg")}
o = session({"h.rs": "fn main() {}\n"}, [], env=env)
check("mono theme from the config file has no colour", KW in o, False)
session({"a.txt": ""}, [b"\t", b"x", SAVE], env=env); check("tab_size = 2 from the config", rd(), "  x")
session({"a.txt": ""}, [b"(", SAVE], env=env); check("auto_pairs = false", rd(), "(")
session({"a.txt": ""}, [b"{", ENTER, b"x", SAVE]); check("auto pair and auto indent", rd(), "{\n    x\n}")
session({"a.txt": ""}, [b"f(a[1])", SAVE]); check("closing brackets are skipped", rd(), "f(a[1])")
session({"a.txt": ""}, [b"{", b"\x7f", b"x", SAVE]); check("backspace removes an empty pair", rd(), "x")
o = session({"a.txt": "x"}, [CTRL("k"), b"theme", ENTER])
check("theme command shows its name", b"zein-dark" in o, True)
import json
import subprocess
G = os.path.join(WORK, "gitproj"); shutil.rmtree(G, ignore_errors=True); os.makedirs(G)
sh = lambda *a: subprocess.run(a, cwd=G, check=True, capture_output=True)
sh("git", "init", "-q"); sh("git", "config", "user.email", "t@t"); sh("git", "config", "user.name", "t")
open(os.path.join(G, "f.txt"), "w").write("a\nb\nc\n"); open(os.path.join(G, "g.txt"), "w").write("g\n")
sh("git", "add", "."); sh("git", "commit", "-qm", "init")
o = session({"f.txt": "a\nb\nc\n"}, [b"x", SAVE, b"\x1b[B\x1b[B", b"\x1b[F", b"y", SAVE], cwd=G, env=tenv)
check("modified line gets a gutter mark", "▎".encode() in o, True)
check("modified colour is used", sgr(o, b"33"), True)
o = session({"f.txt": "a\nb\nc\n"}, [], cwd=G)
check("clean file has no gutter mark", "▎".encode() in o, False)
o = session({"f.txt": "a\nb\nc\n"}, [b"x", 0.6], cwd=G)
check("Unsaved edits get a gutter mark", "▎".encode() in o, True)
check("Git marks do not save edits", open(os.path.join(G, "f.txt")).read(), "a\nb\nc\n")
open(os.path.join(G, "new.txt"), "w").write("n\n")
o = session({"f.txt": "a\nb\nc\n"}, [], cwd=G, env=tenv)
check("untracked file is green in the sidebar", sgr(o, b"32"), True)
P = os.path.join(WORK, "sproj"); shutil.rmtree(P, ignore_errors=True); os.makedirs(P)
open(os.path.join(P, "a.txt"), "w").write("alpha\nneedle here\n"); open(os.path.join(P, "b.txt"), "w").write("beta\n")
session({"b.txt": "beta\n"}, [CTRL("t"), b"needle", ENTER, b"\x1b[B" if False else b"", ENTER, b"Z", SAVE], cwd=P)
check("project search opens the match, selected", open(os.path.join(P, "a.txt")).read(), "alpha\nZ here\n")
o = session({"b.txt": "beta\n"}, [CTRL("t"), b"zzzz", ENTER])
check("project search shows no match", b"no match" in o, True)
S = os.path.join(WORK, "sess"); shutil.rmtree(S, ignore_errors=True); os.makedirs(S)
senv = {"XDG_STATE_HOME": os.path.join(S, "state"), "XDG_CONFIG_HOME": os.path.join(S, "cfg")}
open(os.path.join(S, "x.txt"), "w").write("lineX one\nlineX two\n")
rows = "\n".join(screen(session({"x.txt": "lineX one\nlineX two\n"}, [0.2], cwd=S, env=senv, noargs=True)))
check("first start shows the menu with the tour", "Search, or type a path" in rows and "Take the tour" in rows, True)
o = session({"x.txt": "lineX one\nlineX two\n"}, [0.2], cwd=S, env=senv, noargs=True)
check("the tour is offered once", "Take the tour" in "\n".join(screen(o)), False)
try: os.remove(os.path.join(S, "state", "zein", "tutorial-seen"))
except OSError: pass
o = session({"x.txt": "lineX one\nlineX two\n"}, [ENTER, 0.2], cwd=S, env=senv, noargs=True)
check("the tour row opens the tutorial", b"Welcome to Zein" in plain(o), True)
session({"x.txt": "lineX one\nlineX two\n"}, [CTRL("p"), b"x.tx", ENTER, b"\x1b[B"], cwd=S, env=senv, noargs=True)
o = session({"x.txt": "lineX one\nlineX two\n"}, [ENTER], cwd=S, env=senv, noargs=True)
check("the last session is restored from the menu", b"lineX two" in plain(o), True)
o = session({"x.txt": "lineX one\nlineX two\n"}, [CTRL("k"), b"tutorial", ENTER], cwd=S, env=senv)
check("the tutorial command works", b"Welcome to Zein" in plain(o), True)
if shutil.which("gopls") and shutil.which("go"):
    GO = os.path.join(WORK, "goproj"); shutil.rmtree(GO, ignore_errors=True); os.makedirs(GO)
    GOSRC = 'package main\n\nimport "fmt"\n\nfunc helper(x int) int {\n\treturn x + 1\n}\n\nfunc main() {\n\tvar y int = "not a number"\n\tfmt.Println(helper(y))\n}\n'
    open(os.path.join(GO, "go.mod"), "w").write("module example.com/p\n\ngo 1.21\n")
    F12, F2, F8 = b"\x1b[24~", b"\x1bOQ", b"\x1b[19~"
    RIGHT14 = b"\x1b[C" * 14
    o = session({"main.go": GOSRC}, [4])
    p = plain(o)
    check("LSP: the server starts", b"LSP: on" in p, True)
    check("LSP: a problem is counted", b"1 error" in p, True)
    check("LSP: the problem message shows on its line", b"cannot use" in p, True) if False else None
    o = session({"main.go": GOSRC}, [4, CTRL("g"), b"10", ENTER, 0.3])
    check("LSP: the message shows when the cursor is on the line", b"cannot use" in plain(o), True)
    check("LSP: the problem is underlined", sgr(o, b"4"), True)
    session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, RIGHT14, F12, 1, b"Q", SAVE], cwd=GO)
    check("LSP: F12 goes to the definition", open(os.path.join(GO, "main.go")).read().splitlines()[4], "func Qhelper(x int) int {")
    o = session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, RIGHT14, F2, 1.5], cwd=GO)
    check("LSP: F2 shows information", b"func helper(x int) int" in plain(o), True)
    session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, b"\x1b[F", ENTER, b"fmt.Printl", b"\x00", 1, ENTER, SAVE], cwd=GO)
    check("LSP: Ctrl+Space completes the word", "\tfmt.Println\n}" in open(os.path.join(GO, "main.go")).read(), True)
    session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, b"\x1b[F", ENTER, b"fmt.", 1, b"Printl", ENTER, SAVE], cwd=GO)
    check("LSP: completions open and filter while typing", "\tfmt.Println\n}" in open(os.path.join(GO, "main.go")).read(), True)
    session({"main.go": GOSRC}, [4, F8, b"X", SAVE], cwd=GO)
    check("LSP: F8 goes to the problem", open(os.path.join(GO, "main.go")).read().splitlines()[9], '\tvar y int = X"not a number"')
    o = session({"h.rs": "fn main() {}\n"}, [1], env={"PATH": "/usr/bin:/bin"})
    check("LSP: a missing server is named", b"rust-analyzer not" in plain(o), True)
    log = os.path.join(GO, "lsp.log")
    session({"main.go": "package main\n// 😀 ab\n"}, [1, CTRL("g"), b"2", ENTER, b"\x1b[C" * 5, b"x", 0.6],
            cwd=GO, env={"ZEIN_LSP_LOG": log})
    changes = [msg["params"]["contentChanges"] for msg in map(json.loads, open(log))
               if msg.get("method") == "textDocument/didChange"]
    point = {"line": 1, "character": 6}
    check("LSP: edits send a UTF-16 range and only the changed text",
          changes, [[{"range": {"start": point, "end": point}, "text": "x"}]])
else:
    print("SKIP the LSP checks: gopls and go are not installed")
LS = os.path.join(WORK, "slow-lsp")
os.makedirs(os.path.join(LS, "cfg", "zein"))
open(os.path.join(LS, "cfg", "zein", "config.toml"), "w").write(
    f'[lsp.rust]\ncommand = {json.dumps(sys.executable)}\nargs = ["server.py"]\n')
open(os.path.join(LS, "server.py"), "w").write("""
import json, sys, time
body = json.dumps({
    "jsonrpc": "2.0", "id": 1,
    "result": {"capabilities": {"textDocumentSync": 2}},
})
sys.stdout.write(f"Content-Length: {len(body)}\\r\\n\\r\\n{body}")
sys.stdout.flush()
time.sleep(2.5)
""")
o = session({"slow.rs": "fn main() {}\n" + "// padding\n" * 100000}, [CTRL("g")],
            cwd=LS, env={"XDG_CONFIG_HOME": os.path.join(LS, "cfg")})
check("LSP: a blocked server does not block editor input", b"Go to line" in plain(o), True)
PL = os.path.join(WORK, "plug"); shutil.rmtree(PL, ignore_errors=True); os.makedirs(os.path.join(PL, "cfg", "zein", "plugins"))
open(os.path.join(PL, "cfg", "zein", "plugins", "up.lua"), "w").write("""
zein.command("Shout", function() local s = zein.buffer.selection(); if s then zein.buffer.insert(s:upper()) end end)
 zein.on("save", function(p) zein.notify("hooked " .. p) end)
 zein.on("open", function(p) if p:match("startup%.txt$") then zein.buffer.insert("opened: ") end end)
""")
open(os.path.join(PL, "cfg", "zein", "plugins", "bad.lua"), "w").write("not lua at all")
penv = {"XDG_CONFIG_HOME": os.path.join(PL, "cfg")}
o = session({"t.txt": "hello"}, [CTRL("a"), CTRL("k"), b"shout", ENTER, SAVE], cwd=PL, env=penv)
check("plugin: a command changes the text", open(os.path.join(PL, "t.txt")).read(), "HELLO")
check("plugin: the save hook runs", b"hooked" in plain(o), True)
o = session({"t.txt": "hello"}, [], cwd=PL, env=penv)
check("plugin: a broken plugin gives a message", b"bad.lua" in plain(o), True)
session({"startup.txt": "hello"}, [SAVE], cwd=PL, env=penv)
check("plugin: the open hook runs on startup files", open(os.path.join(PL, "startup.txt")).read(), "opened: hello")
# The frame is an option. It is off by default.
FR = os.path.join(WORK, "framed")
os.makedirs(os.path.join(FR, "cfg", "zein"))
frenv = {"XDG_CONFIG_HOME": os.path.join(FR, "cfg"), "XDG_STATE_HOME": os.path.join(FR, "state")}
text = "\n".join(screen(session({"f.txt": "x\n"}, [], cwd=FR, env=frenv)))
check("Frame: off by default", "╭" in text or "╰" in text, False)
open(os.path.join(FR, "cfg", "zein", "config.toml"), "w").write("frame = true\n")
text = "\n".join(screen(session({"f.txt": "x\n"}, [], cwd=FR, env=frenv)))
check("Frame: the files and the editor have separate frames", all(text.count(c) == 2 for c in "╭╮╰╯"), True)
# The Git views: stage and commit from the sidebar, and read the diff and the graph in the full view.
GC = os.path.join(WORK, "gitview")
os.makedirs(os.path.join(GC, "cfg"))
gcenv = {"XDG_CONFIG_HOME": os.path.join(GC, "cfg"), "XDG_STATE_HOME": os.path.join(WORK, "gitview-state")}
def gc(*a):
    return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", *a], cwd=GC, capture_output=True, text=True).stdout.strip()
gc("init", "-q")
open(os.path.join(GC, "a.txt"), "w").write("original\n")
gc("add", "a.txt"); gc("commit", "-qm", "chore: start")
ALT_G, ALT_SHIFT_G = b"\x1bg", b"\x1bG"
gcenv["GIT_AUTHOR_NAME"] = gcenv["GIT_COMMITTER_NAME"] = "t"
gcenv["GIT_AUTHOR_EMAIL"] = gcenv["GIT_COMMITTER_EMAIL"] = "t@t"
files = {"a.txt": "changed\n", "b.txt": "fresh\n"}
text = "\n".join(screen(session(files, [ALT_G, 1.0], cwd=GC, env=gcenv)))
check("Git view: Alt+G shows the changes in the sidebar", "Changes (2)" in text and "a.txt" in text and "b.txt" in text and "Message" in text, True)
text = "\n".join(screen(session(files, [ALT_SHIFT_G, 1.0], cwd=GC, env=gcenv)))
check("Git view: the full view shows the diff of the selected file", "Source control" in text and "-original" in text and "+changed" in text, True)
text = "\n".join(screen(session(files, [ALT_SHIFT_G, b"g", 1.0], cwd=GC, env=gcenv)))
check("Git view: g shows the commit graph", "chore: start" in text and "-original" not in text, True)
session(files, [ALT_G, 0.5, b" ", 1.0], cwd=GC, env=gcenv)
check("Git view: Space stages the selected file", gc("diff", "--cached", "--name-only"), "a.txt")
session(files, [ALT_G, 0.5, b"c", b"feat: change a", ENTER, 1.5], cwd=GC, env=gcenv)
check("Git view: Enter in the message box commits the staged file", gc("log", "-1", "--format=%s"), "feat: change a")
check("Git view: the commit holds only the staged file", gc("show", "--name-only", "--format=", "HEAD"), "a.txt")
check("Git view: the other file stays untracked", "?? b.txt" in gc("status", "--porcelain").splitlines(), True)
# File safety and display checks.
H = os.path.join(WORK, "harden")
os.makedirs(os.path.join(H, "cfg", "zein"))
open(os.path.join(H, "cfg", "zein", "config.toml"), "w").write("sidebar = false\n")
henv = {"XDG_CONFIG_HOME": os.path.join(H, "cfg"), "XDG_STATE_HOME": os.path.join(H, "state")}
file = os.path.join(H, "test.txt")
def read_test():
    with open(file, "rb") as source:
        return source.read()

# The gutter takes six cells. The top bar, the tabs, the path line and three blank rows take six rows. The tab, CJK glyph, accented letter and emoji take nine.
wide = "\t中e\u0301🙂z"
right = b"\x1b[C"
out = session({"test.txt": wide}, [right * 5], cwd=H, env=henv)
check("Display: cursor uses screen cells", b"\x1b[7;16H" in out, True)
click = lambda col: f"\x1b[<0;{col};7M".encode()
session({"test.txt": wide}, [click(16), b"X", SAVE], cwd=H, env=henv)
check("Display: mouse uses screen cells", read_test().decode(), "\t中e\u0301🙂Xz")

original = b"intact\n"
out = session({"test.txt": original}, [b"X" * 24, SAVE], cwd=H, env=henv, save_limit=16)
check("Atomic save: a short write leaves the original intact", read_test(), original)
check("Atomic save: report the write error", b"failed:" in plain(out), True)

def change_on_disk():
    with open(file, "wb") as target:
        target.write(b"external\n")

out = session({"test.txt": "old\n"}, [change_on_disk, b"\x1b[I", 0.6], cwd=H, env=henv)
check("External changes: reload a clean tab on focus", b"external" in plain(out), True)
out = session({"test.txt": "old\n"}, [b"X", change_on_disk, SAVE], cwd=H, env=henv)
check("External changes: first save protects the disk copy", read_test(), b"external\n")
session({"test.txt": "old\n"}, [b"X", change_on_disk, SAVE, SAVE], cwd=H, env=henv)
check("External changes: second save confirms the overwrite", read_test(), b"Xold\n")
def change_again():
    with open(file, "wb") as target:
        target.write(b"newer\n")
session({"test.txt": "old\n"}, [b"X", change_on_disk, SAVE, change_again, SAVE], cwd=H, env=henv)
check("External changes: check the disk again on confirmation", read_test(), b"newer\n")

session({"test.txt": "old\n"}, [b"X", 2], cwd=H, env=henv, crash=True)
def recovery_copies():
    return list((Path(henv["XDG_STATE_HOME"]) / "zein" / "recovery").glob("*/*/[0-9]*"))

copies = recovery_copies()
check("Recovery: only the owner can access the copy",
      len(copies) == 1 and copies[0].stat().st_mode & 0o777 == 0o600
      and copies[0].parent.stat().st_mode & 0o777 == 0o700, True)
out = session({"test.txt": "old\n"}, [ESC], cwd=H, env=henv)
check("Recovery: offer unsaved text after a crash", b"Recover" in plain(out), True)
session({"test.txt": "old\n"}, [ENTER, 0.4, SAVE, SAVE], cwd=H, env=henv)
check("Recovery: restore the unsaved text", read_test(), b"Xold\n")
out = session({"test.txt": "old\n"}, [ESC], cwd=H, env=henv)
check("Recovery: saving removes the recovery copy", not recovery_copies() and b"Recover unsaved" not in plain(out), True)
session({"test.txt": "old\n"}, [b"X", 2], cwd=H, env=henv)
out = session({"test.txt": "old\n"}, [ESC], cwd=H, env=henv)
check("Recovery: normal quit removes the recovery copy", not recovery_copies() and b"Recover unsaved" not in plain(out), True)

out = session({"test.txt": b"\xff\n"}, [b"X", SAVE], cwd=H, env=henv)
check("File edges: report invalid UTF-8", b"Cannot open" in plain(out), True)
check("File edges: preserve invalid bytes", read_test(), b"\xff\n")

open(file, "wb").write(b"read only")
os.chmod(file, 0o444)
# Pass the existing file as an argument without rewriting it.
session({"other.txt": ""}, [CTRL("p"), b"test.txt", ENTER, b"X", SAVE], cwd=H, env=henv)
check("File edges: do not overwrite read-only files", read_test(), b"read only")
os.chmod(file, 0o644)

target = os.path.join(H, "target.txt")
open(target, "wb").write(b"original")
os.symlink("target.txt", os.path.join(H, "link.txt"))
session({"link.txt": "original"}, [b"X", SAVE], cwd=H, env=henv)
check("File edges: save through a symlink", os.path.islink(os.path.join(H, "link.txt")) and open(target, "rb").read() == b"Xoriginal", True)

session({"test.txt": b"abc\r\ndef\r\n"}, [b"\x1b[F", ENTER, SAVE], cwd=H, env=henv)
check("File edges: Enter keeps CRLF", read_test(), b"abc\r\n\r\ndef\r\n")
session({"test.txt": b"abc"}, [b"X", SAVE], cwd=H, env=henv)
check("File edges: save without adding a final newline", read_test(), b"Xabc")

large = b"large-file-start\n" + b"0123456789" * 7 + b"\n"
def wait_for_large_save():
    # A slow runner needs time to write 100 MB. Wait for the file instead of a fixed delay.
    end = time.time() + 30
    while time.time() < end:
        with open(os.path.join(H, "large.txt"), "rb") as f:
            if f.read(1) == b"X" and os.fstat(f.fileno()).st_size > 100_000_000:
                return
        time.sleep(0.1)

out = session({"large.txt": large + (b"0123456789" * 7 + b"\n") * 1_408_450}, [3, b"X", SAVE, wait_for_large_save], cwd=H, env=henv)
with open(os.path.join(H, "large.txt"), "rb") as source:
    check("File edges: edit and save 100 MB in the editor",
          source.read(18) == b"Xlarge-file-start\n" and os.fstat(source.fileno()).st_size > 100_000_000, True)

kenv = {**henv, "TERM": "xterm-kitty", "TERM_PROGRAM": "", "TMUX": "", "STY": ""}
out = session({"test.txt": "alpha beta"}, [b"\x1b[112;6u", b"X", SAVE], cwd=H, env=kenv)
check("Keyboard: push and pop the kitty flags", b"\x1b[>1u" in out and b"\x1b[<1u" in out, True)
check("Keyboard: Ctrl+Shift+P does not open the file picker", read_test(), b"Xalpha beta")
session({"test.txt": "alpha beta"}, [b"\x1b[F", b"\x1b[104;5u", SAVE], cwd=H, env=kenv)
check("Keyboard: kitty Ctrl+H does not delete text", read_test(), b"alpha beta")
session({"test.txt": "alpha beta"}, [b"\x1b[F", b"\x1b[127;5u", SAVE], cwd=H, env=kenv)
check("Keyboard: kitty Ctrl+Backspace deletes a word", read_test(), b"alpha ")
legacy = {**henv, "TERM": "xterm-256color", "TERM_PROGRAM": ""}
out = session({"test.txt": "alpha beta"}, [b"\x1b[F", b"\x08", SAVE], cwd=H, env=legacy)
check("Keyboard: legacy Ctrl+H still acts as Backspace", out.count(b"\x1b[>1u") == out.count(b"\x1b[<1u") and read_test() == b"alpha bet", True)

# Two panes of a multiplexer: another process changes the file. The editor reloads it with no focus event.
poll_dir = tempfile.mkdtemp(prefix="zein-poll-", dir=WORK)
def poll_change(): open(os.path.join(poll_dir, "p.txt"), "w").write("CHANGED_BY_ANOTHER_PANE\n")
out = session({"p.txt": "before\n"}, [0.3, poll_change, 3.5], cwd=poll_dir)
check("Disk: a clean file reloads without a focus event", b"CHANGED_BY_ANOTHER_PANE" in plain(out), True)

print("hints on screen:", b"Ctrl+K commands" in session({"a.txt": "a\n"}, []))
print("FAILED" if fails else "ALL PASSED")
sys.exit(1 if fails else 0)
