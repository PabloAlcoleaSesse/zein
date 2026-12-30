#!/usr/bin/env python3
"""Play a scripted session of zein in the terminal that runs this program, for a screen recording.

Run it through live-demo.sh. It starts zein on a pseudo-terminal, passes the terminal replies to zein,
and sends the keys of the script, with pauses. It reads and writes nothing but the demo folder.
"""
import fcntl, os, pty, select, signal, struct, sys, termios, time, tty

ZEIN = os.path.join(os.environ["ZEIN_BIN"], "zein")
CTRL = lambda c: bytes([ord(c) & 0x1F])
ENTER, ESC, BACK = b"\r", b"\x1b", b"\x7f"
UP, DOWN, RIGHT, LEFT = b"\x1b[A", b"\x1b[B", b"\x1b[C", b"\x1b[D"
ALT = lambda c: b"\x1b" + c.encode()
CONFIG = 'name = "Ada"\ntheme = "%s"\nicons = true\ntint_chrome = %s\n' % (os.environ.get("ZEIN_THEME", "zein-dark"), os.environ.get("ZEIN_TINT", "true"))  # the same as env.sh


def typed(text, delay=0.07):
    return [(c.encode(), delay) for c in text]


def key(k, wait=0.6):
    return [(k, wait)]


def palette(query, wait=1.0):
    return key(CTRL("k"), 0.7) + typed(query) + [(b"", 0.7)] + key(ENTER, wait)


def goto(n):
    return key(CTRL("g"), 0.4) + typed(str(n)) + key(ENTER, 0.8)


def pause(s):
    return [(b"", s)]


def scene_tideline():
    s = []
    s += pause(4.0)
    s += typed("tideline") + pause(0.6) + key(ENTER, 2.0)
    s += key(CTRL("p"), 0.6) + typed("tides") + pause(0.8) + key(ENTER, 1.8)
    s += goto(6) + key(RIGHT, 0.1) * 12 + pause(0.4)
    s += key(CTRL("d"), 0.7) * 4 + pause(0.8) + typed("Component") + pause(1.5)
    s += key(CTRL("z"), 0.4) * 9 + pause(1.0)
    s += palette("wrap", 1.5)
    s += key(CTRL("p"), 0.6) + typed("main") + pause(0.8) + key(ENTER, 1.5)
    s += goto(5) + pause(2.0)
    s += palette("blame", 3.0)
    s += key(ALT("g"), 2.5) + pause(1.5) + key(ESC, 1.0)
    s += palette("graph", 2.5) + key(ESC, 1.0)
    s += key(CTRL("t"), 0.6) + typed("height") + key(ENTER, 2.0) + key(DOWN, 0.6) * 2 + pause(1.2)
    s += key(ESC, 0.8)
    s += palette("settings", 1.5) + key(DOWN, 0.2) * 12 + pause(1.0) + key(UP, 0.2) * 6 + pause(1.0) + key(ESC, 1.0)
    return s


class ChildExit(Exception):
    """zein ended, so the scene ends."""


CURRENT = {}


def resize(*_):
    """Give zein the size of the real terminal. Ignore a zein that has ended."""
    if not CURRENT:
        return
    try:
        rows, cols, x, y = struct.unpack("HHHH", fcntl.ioctl(sys.stdout.fileno(), termios.TIOCGWINSZ, b"\0" * 8))
        fcntl.ioctl(CURRENT["fd"], termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, x, y))
        os.kill(CURRENT["pid"], signal.SIGWINCH)
    except OSError:
        pass


def start(cwd):
    CURRENT.clear()
    signal.signal(signal.SIGWINCH, resize)
    pid, fd = pty.fork()
    if pid == 0:
        signal.signal(signal.SIGWINCH, signal.SIG_DFL)
        os.chdir(cwd)
        os.execv(ZEIN, [ZEIN])
    CURRENT.update(pid=pid, fd=fd)
    resize()
    return pid, fd


def pump(fd, timeout):
    """Copy the output of zein to the screen, and the replies of the terminal to zein."""
    r, _, _ = select.select([fd, sys.stdin.fileno()], [], [], timeout)
    if fd in r:
        try:
            data = os.read(fd, 65536)
        except OSError:
            raise ChildExit
        if not data:
            raise ChildExit
        os.write(sys.stdout.fileno(), data)
    if sys.stdin.fileno() in r:
        os.write(fd, os.read(sys.stdin.fileno(), 65536))


def run(steps, fd):
    for data, wait in steps:
        if data:
            os.write(fd, data)
        end = time.time() + wait
        while time.time() < end:
            pump(fd, min(0.03, max(0.0, end - time.time())))


def play(steps, fd):
    try:
        run(steps, fd)
    except (ChildExit, OSError):
        pass


def stop(pid):
    CURRENT.clear()
    try:
        os.kill(pid, signal.SIGTERM)
        os.waitpid(pid, 0)
    except OSError:
        pass


def scene_go():
    s = pause(3.0) + key(CTRL("p"), 0.6) + typed("ledger") + key(ENTER, 4.0)
    s += goto(32) + pause(1.0) + palette("format", 2.5)
    s += goto(13) + key(RIGHT, 0.1) * 7 + palette("rename", 1.0) + key(BACK, 0.1) * 5 + typed("sumAll") + pause(0.8) + key(ENTER, 2.5)
    s += palette("references", 2.5) + key(ESC, 0.8)
    s += palette("go to a symbol", 2.5) + key(ESC, 1.5)
    return s


def main():
    demo = os.environ["ZEIN_DEMO"]
    # A recording program makes this file when it is ready. Then the session starts.
    go_file = os.environ.get("ZEIN_START_FILE")
    while go_file and not os.path.exists(go_file):
        time.sleep(0.1)
    old = termios.tcgetattr(sys.stdin.fileno())
    tty.setraw(sys.stdin.fileno())
    try:
        pid, fd = start(demo)
        play(scene_tideline(), fd)
        # Leave zein. The second press confirms when a tab has changes.
        play(key(CTRL("q"), 1.0) + key(CTRL("q"), 1.0), fd)
        stop(pid)
        # The settings scene changed the theme. Put the config back for the next part.
        with open(os.path.join(os.environ["XDG_CONFIG_HOME"], "zein", "config.toml"), "w") as f:
            f.write(CONFIG)
        # The Go project: format, rename, references and symbols.
        pid, fd = start(os.path.join(demo, "ledger"))
        play(scene_go(), fd)
        stop(pid)
    finally:
        termios.tcsetattr(sys.stdin.fileno(), termios.TCSADRAIN, old)
        sys.stdout.write("\x1b[?25h\x1b[0m\n")


if __name__ == "__main__":
    main()
