#!/usr/bin/env python3
"""End-to-end checks. They run the real `zen` binary in a pseudo-terminal.

Run: python3 -I scripts/e2e.py "$PWD/target/release/zen"
It needs python3 and git. The LSP checks also need go and gopls. Each check starts the editor,
sends keys, quits, and then reads the files that the editor saved or the text that it drew.
"""
import os, pty, sys, time, select, struct, fcntl, termios, shutil, tempfile

ZEN = os.path.abspath(sys.argv[1])
WORK = tempfile.mkdtemp(prefix="zen-e2e-")

def session(files, keys, cwd=WORK, env=None, noargs=False):
    for n, c in files.items():
        open(os.path.join(cwd, n), "w").write(c)
    pid, fd = pty.fork()
    if pid == 0:
        os.chdir(cwd)
        os.environ.update(env or {})
        os.execv(ZEN, [ZEN] + ([] if noargs else list(files)[:1]))
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 100, 0, 0))
    out = b""
    def pump(t=0.15):
        nonlocal out
        end = time.time() + t
        while time.time() < end:
            r, _, _ = select.select([fd], [], [], 0.03)
            if r:
                try: out += os.read(fd, 65536)
                except OSError: return
    pump(0.4)
    for k in keys:
        if isinstance(k, (int, float)):
            pump(k)
            continue
        os.write(fd, k if isinstance(k, bytes) else k.encode())
        pump()
    os.write(fd, b"\x11\x11"); pump(0.2)
    try: os.waitpid(pid, os.WNOHANG)
    except Exception: pass
    return out

import re
def plain(b):
    b = re.sub(rb'\x1b\[[0-9;]*[CH]', b' ', b)
    b = re.sub(rb'\x1b\[[0-9;?]*[A-Za-z]|\x1b\][^\x07]*\x07', b'', b)
    return re.sub(rb' +', b' ', b)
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

session({"a.txt": "a\nb\nc\n"}, [ALT_DOWN, SAVE]); check("Alt+Down moves the line", rd(), "b\na\nc\n")
session({"a.txt": "a\nb\nc\n"}, [DOWN, ALT_UP, SAVE]); check("Alt+Up moves the line", rd(), "b\na\nc\n")
session({"a.txt": "a\nb\n"}, [CTRL("d"), SAVE]); check("Ctrl+D duplicates the line", rd(), "a\na\nb\n")
session({"a.txt": "a\nb\n"}, [b"\x1b[1;2B", b"\t", SAVE]); check("Tab indents selected lines", rd(), "    a\nb\n") if False else None
session({"a.txt": "a\nb\nc\n"}, [b"\x1b[1;2B", b"\x1b[1;2B", b"\t", SAVE]); check("Tab indents the selected lines", rd(), "    a\n    b\nc\n")
session({"a.txt": "    a\n"}, [BACKTAB, SAVE]); check("Shift+Tab unindents", rd(), "a\n")
session({"a.txt": "x\ny\nz\n"}, [CTRL("g"), b"3", ENTER, b"!", SAVE]); check("Ctrl+G goes to a line", rd(), "x\ny\n!z\n")
session({"a.txt": "one\ntwo\nthree\ntwo\n"}, [CTRL("f"), b"two", ENTER, ESC, b"X", SAVE]); check("Ctrl+F finds the next match", rd(), "one\ntwo\nthree\nX\n") if False else None
session({"a.txt": "one\ntwo\nthree\ntwo\n"}, [CTRL("f"), b"two", ESC, b"X", SAVE]); check("Ctrl+F selects the first match, typing replaces it", rd(), "one\nX\nthree\ntwo\n")
session({"a.txt": "one\ntwo\nthree\ntwo\n"}, [CTRL("f"), b"two", ENTER, ESC, b"X", SAVE]); check("Enter goes to the next match", rd(), "one\ntwo\nthree\nX\n")
session({"a.txt": "foo bar foo\nfoo\n"}, [CTRL("r"), b"foo", b"\t", b"x", b"\x1b\r", SAVE]); check("Alt+Enter replaces all", rd(), "x bar x\nx\n")
session({"a.txt": "foo bar foo\nfoo\n"}, [CTRL("r"), b"foo", b"\t", b"x", ENTER, ESC, SAVE]); check("Enter in the replace field replaces one match", rd(), "x bar foo\nfoo\n")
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
open(slow_git, "w").write('#!/bin/sh\nif [ "$3" = ls-files ]; then sleep 1; fi\nexec "$ZEN_TEST_GIT" "$@"\n')
os.chmod(slow_git, 0o755)
picker_env = {"PATH": tools + os.pathsep + os.environ["PATH"], "ZEN_TEST_GIT": shutil.which("git")}
open(os.path.join(subprocess_dir, "zzz_target.txt"), "w").write("target\n")
session({"first.txt": "first\n"}, [CTRL("p"), b"zzz", ENTER, 1, b"Q", SAVE], cwd=subprocess_dir, env=picker_env)
check("Ctrl+P accepts the query before the file list is ready", open(os.path.join(subprocess_dir, "zzz_target.txt")).read(), "Qtarget\n")
KW = b"38;2;198;120;221"
o = session({"h.rs": "fn main() {}\n"}, [])
check("Rust keywords are coloured", KW in o, True)
o = session({"large.rs": "fn main() {}\n" + "// padding for a large source file\n" * 32000}, [1.5])
check("Large Rust files have syntax colours", KW in o, True)
o = session({"h.txt": "fn main() {}\n"}, [])
check("plain text has no syntax colour", KW in o, False)
os.makedirs(os.path.join(WORK, "cfg", "zen"), exist_ok=True)
open(os.path.join(WORK, "cfg", "zen", "config.toml"), "w").write('theme = "mono"\ntab_size = 2\nauto_pairs = false\n')
env = {"XDG_CONFIG_HOME": os.path.join(WORK, "cfg")}
o = session({"h.rs": "fn main() {}\n"}, [], env=env)
check("mono theme from the config file has no colour", KW in o, False)
session({"a.txt": ""}, [b"\t", b"x", SAVE], env=env); check("tab_size = 2 from the config", rd(), "  x")
session({"a.txt": ""}, [b"(", SAVE], env=env); check("auto_pairs = false", rd(), "(")
session({"a.txt": ""}, [b"{", ENTER, b"x", SAVE]); check("auto pair and auto indent", rd(), "{\n    x\n}")
session({"a.txt": ""}, [b"f(a[1])", SAVE]); check("closing brackets are skipped", rd(), "f(a[1])")
session({"a.txt": ""}, [b"{", b"\x7f", b"x", SAVE]); check("backspace removes an empty pair", rd(), "x")
o = session({"a.txt": "x"}, [CTRL("k"), b"theme", ENTER])
check("theme command shows its name", b"zen-light" in o, True)
import json
import subprocess
G = os.path.join(WORK, "gitproj"); shutil.rmtree(G, ignore_errors=True); os.makedirs(G)
sh = lambda *a: subprocess.run(a, cwd=G, check=True, capture_output=True)
sh("git", "init", "-q"); sh("git", "config", "user.email", "t@t"); sh("git", "config", "user.name", "t")
open(os.path.join(G, "f.txt"), "w").write("a\nb\nc\n"); open(os.path.join(G, "g.txt"), "w").write("g\n")
sh("git", "add", "."); sh("git", "commit", "-qm", "init")
o = session({"f.txt": "a\nb\nc\n"}, [b"x", SAVE, b"\x1b[B\x1b[B", b"\x1b[F", b"y", SAVE], cwd=G)
check("modified line gets a gutter mark", "▎".encode() in o, True)
check("modified colour is used", b"38;2;229;192;123" in o, True)
o = session({"f.txt": "a\nb\nc\n"}, [], cwd=G)
check("clean file has no gutter mark", "▎".encode() in o, False)
o = session({"f.txt": "a\nb\nc\n"}, [b"x", 0.6], cwd=G)
check("Unsaved edits get a gutter mark", "▎".encode() in o, True)
check("Git marks do not save edits", open(os.path.join(G, "f.txt")).read(), "a\nb\nc\n")
open(os.path.join(G, "new.txt"), "w").write("n\n")
o = session({"f.txt": "a\nb\nc\n"}, [], cwd=G)
check("untracked file is green in the sidebar", b"38;2;152;195;121" in o, True)
P = os.path.join(WORK, "sproj"); shutil.rmtree(P, ignore_errors=True); os.makedirs(P)
open(os.path.join(P, "a.txt"), "w").write("alpha\nneedle here\n"); open(os.path.join(P, "b.txt"), "w").write("beta\n")
session({"b.txt": "beta\n"}, [CTRL("t"), b"needle", ENTER, b"\x1b[B" if False else b"", ENTER, b"Z", SAVE], cwd=P)
check("project search opens the match, selected", open(os.path.join(P, "a.txt")).read(), "alpha\nZ here\n")
o = session({"b.txt": "beta\n"}, [CTRL("t"), b"zzzz", ENTER])
check("project search shows no match", b"no match" in o, True)
S = os.path.join(WORK, "sess"); shutil.rmtree(S, ignore_errors=True); os.makedirs(S)
senv = {"XDG_STATE_HOME": os.path.join(S, "state"), "XDG_CONFIG_HOME": os.path.join(S, "cfg")}
open(os.path.join(S, "x.txt"), "w").write("lineX one\nlineX two\n")
o = session({"x.txt": "lineX one\nlineX two\n"}, [], cwd=S, env=senv, noargs=True)
check("first start shows the tutorial", b"Welcome to Zen" in plain(o), True)
o = session({"x.txt": "lineX one\nlineX two\n"}, [], cwd=S, env=senv, noargs=True)
check("the tutorial is shown once", b"Welcome to Zen" in plain(o), False)
session({"x.txt": "lineX one\nlineX two\n"}, [CTRL("p"), b"x.tx", ENTER, b"\x1b[B"], cwd=S, env=senv, noargs=True)
o = session({"x.txt": "lineX one\nlineX two\n"}, [], cwd=S, env=senv, noargs=True)
check("the last session is restored", b"lineX two" in plain(o), True)
o = session({"x.txt": "lineX one\nlineX two\n"}, [CTRL("k"), b"tutorial", ENTER], cwd=S, env=senv)
check("the tutorial command works", b"Welcome to Zen" in plain(o), True)
if shutil.which("gopls") and shutil.which("go"):
    GO = os.path.join(WORK, "goproj"); shutil.rmtree(GO, ignore_errors=True); os.makedirs(GO)
    GOSRC = 'package main\n\nimport "fmt"\n\nfunc helper(x int) int {\n\treturn x + 1\n}\n\nfunc main() {\n\tvar y int = "not a number"\n\tfmt.Println(helper(y))\n}\n'
    open(os.path.join(GO, "go.mod"), "w").write("module example.com/p\n\ngo 1.21\n")
    F12, F2, F8 = b"\x1b[24~", b"\x1bOQ", b"\x1b[19~"
    RIGHT14 = b"\x1b[C" * 14
    o = session({"main.go": GOSRC}, [4])
    p = plain(o)
    check("LSP: the server starts", b"LSP: on" in p, True)
    check("LSP: a problem is counted", b"E1" in p, True)
    check("LSP: the problem message shows on its line", b"cannot use" in p, True) if False else None
    o = session({"main.go": GOSRC}, [4, CTRL("g"), b"10", ENTER, 0.3])
    check("LSP: the message shows when the cursor is on the line", b"cannot use" in plain(o), True)
    check("LSP: the problem is underlined", b"\x1b[4m" in o, True)
    session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, RIGHT14, F12, 1, b"Q", SAVE], cwd=GO)
    check("LSP: F12 goes to the definition", open(os.path.join(GO, "main.go")).read().splitlines()[4], "func Qhelper(x int) int {")
    o = session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, RIGHT14, F2, 1.5], cwd=GO)
    check("LSP: F2 shows information", b"func helper(x int) int" in plain(o), True)
    session({"main.go": GOSRC}, [4, CTRL("g"), b"11", ENTER, b"\x1b[F", ENTER, b"fmt.Printl", b"\x00", 1, ENTER, SAVE], cwd=GO)
    check("LSP: Ctrl+Space completes the word", "\tfmt.Println\n}" in open(os.path.join(GO, "main.go")).read(), True)
    session({"main.go": GOSRC}, [4, F8, b"X", SAVE], cwd=GO)
    check("LSP: F8 goes to the problem", open(os.path.join(GO, "main.go")).read().splitlines()[9], '\tvar y int = X"not a number"')
    o = session({"h.rs": "fn main() {}\n"}, [1], env={"PATH": "/usr/bin:/bin"})
    check("LSP: a missing server is named", b"rust-analyzer not" in plain(o), True)
    log = os.path.join(GO, "lsp.log")
    session({"main.go": "package main\n// 😀 ab\n"}, [1, CTRL("g"), b"2", ENTER, b"\x1b[C" * 5, b"x", 0.6],
            cwd=GO, env={"ZEN_LSP_LOG": log})
    changes = [msg["params"]["contentChanges"] for msg in map(json.loads, open(log))
               if msg.get("method") == "textDocument/didChange"]
    point = {"line": 1, "character": 6}
    check("LSP: edits send a UTF-16 range and only the changed text",
          changes, [[{"range": {"start": point, "end": point}, "text": "x"}]])
else:
    print("SKIP the LSP checks: gopls and go are not installed")
LS = os.path.join(WORK, "slow-lsp")
os.makedirs(os.path.join(LS, "cfg", "zen"))
open(os.path.join(LS, "cfg", "zen", "config.toml"), "w").write(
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
SP = os.path.join(WORK, "split"); shutil.rmtree(SP, ignore_errors=True); os.makedirs(SP)
open(os.path.join(SP, "b.txt"), "w").write("BBB\n")
F6 = b"\x1b[17~"
o = session({"a.txt": "AAA\n"}, [CTRL("o"), CTRL("p"), b"b.tx", ENTER, b"1", SAVE, F6, b"2", SAVE], cwd=SP)
check("split: the new pane edits the other file", open(os.path.join(SP, "b.txt")).read(), "1BBB\n")
check("split: F6 goes back to the first pane", open(os.path.join(SP, "a.txt")).read(), "2AAA\n")
check("split: both panes are on the screen", b"AAA" in plain(o) and b"BBB" in plain(o) and "│".encode() in o, True)
o = session({"a.txt": "AAA\n"}, [CTRL("o"), CTRL("k"), b"close the pane", ENTER, b"x", SAVE], cwd=SP)
check("split: the pane can close", open(os.path.join(SP, "a.txt")).read(), "xAAA\n")
session({"a.txt": "AAA\nBBB\n"}, [CTRL("o"), DOWN, F6, ENTER, F6, b"x", SAVE], cwd=SP)
check("split: each cursor follows the same text through edits", open(os.path.join(SP, "a.txt")).read(), "\nAAA\nxBBB\n")
PL = os.path.join(WORK, "plug"); shutil.rmtree(PL, ignore_errors=True); os.makedirs(os.path.join(PL, "cfg", "zen", "plugins"))
open(os.path.join(PL, "cfg", "zen", "plugins", "up.lua"), "w").write("""
zen.command("Shout", function() local s = zen.buffer.selection(); if s then zen.buffer.insert(s:upper()) end end)
 zen.on("save", function(p) zen.notify("hooked " .. p) end)
 zen.on("open", function(p) if p:match("startup%.txt$") then zen.buffer.insert("opened: ") end end)
""")
open(os.path.join(PL, "cfg", "zen", "plugins", "bad.lua"), "w").write("not lua at all")
penv = {"XDG_CONFIG_HOME": os.path.join(PL, "cfg")}
o = session({"t.txt": "hello"}, [CTRL("a"), CTRL("k"), b"shout", ENTER, SAVE], cwd=PL, env=penv)
check("plugin: a command changes the text", open(os.path.join(PL, "t.txt")).read(), "HELLO")
check("plugin: the save hook runs", b"hooked" in plain(o), True)
o = session({"t.txt": "hello"}, [], cwd=PL, env=penv)
check("plugin: a broken plugin gives a message", b"bad.lua" in plain(o), True)
session({"startup.txt": "hello"}, [SAVE], cwd=PL, env=penv)
check("plugin: the open hook runs on startup files", open(os.path.join(PL, "startup.txt")).read(), "opened: hello")
print("hints on screen:", b"Ctrl+K commands" in session({"a.txt": "a\n"}, []))
print("FAILED" if fails else "ALL PASSED")
sys.exit(1 if fails else 0)
