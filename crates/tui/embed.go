package main

import (
	"bytes"
	"image"
	"io"
	"os"
	"os/exec"

	tea "charm.land/bubbletea/v2"
	"charm.land/cvt"
	uv "github.com/charmbracelet/ultraviolet"
	"github.com/creack/pty"
)

// embedded is a program that runs in a pseudo terminal inside the edit area. The bars and the sidebar stay on screen.
type embedded struct {
	term *cvt.SafeEmulator
	pty  *os.File
	cmd  *exec.Cmd
	size image.Point
	tab  int
}

type embedDraw struct{ *embedded }
type embedEnd struct{ *embedded }

func startEmbedded(send func(tea.Msg), cmd *exec.Cmd, area rect, tab int) (*embedded, error) {
	size := image.Pt(max(area.Width, 1), max(area.Height, 1))
	cmd.Env = append(os.Environ(), "TERM=xterm-256color", "COLORTERM=truecolor")
	p, err := pty.StartWithSize(cmd, &pty.Winsize{Rows: uint16(size.Y), Cols: uint16(size.X)})
	if err != nil {
		return nil, err
	}
	e := &embedded{term: cvt.NewSafeEmulator(size.X, size.Y), pty: p, cmd: cmd, size: size, tab: tab}
	// The emulator answers the queries of the program and sends the keys. Both go to the program.
	go forwardAnswers(p, e.term)
	go func() {
		buf := make([]byte, 32<<10)
		for {
			n, err := p.Read(buf)
			if n > 0 {
				_, _ = e.term.Write(buf[:n])
				send(embedDraw{e})
			}
			if err != nil {
				break
			}
		}
		_ = cmd.Wait()
		send(embedEnd{e})
	}()
	return e, nil
}

// forwardAnswers sends the answers of the emulator to the program. The emulator answers the status
// query `CSI 5 n` with `CSI ? 0 n`. A program such as leaf waits 2 seconds for `CSI 0 n` and then goes on.
func forwardAnswers(dst io.Writer, src io.Reader) {
	buf := make([]byte, 4096)
	for {
		n, err := src.Read(buf)
		if n > 0 {
			_, _ = dst.Write(bytes.ReplaceAll(buf[:n], []byte("\x1b[?0n"), []byte("\x1b[0n")))
		}
		if err != nil {
			return
		}
	}
}

func (e *embedded) resize(area rect) {
	size := image.Pt(max(area.Width, 1), max(area.Height, 1))
	if size == e.size {
		return
	}
	e.size = size
	_ = pty.Setsize(e.pty, &pty.Winsize{Rows: uint16(size.Y), Cols: uint16(size.X)})
	e.term.Resize(size.X, size.Y)
}

func (e *embedded) close() {
	if e.cmd.Process != nil {
		_ = e.cmd.Process.Kill()
	}
	_ = e.pty.Close()
	_ = e.term.Close()
}

// key sends a key press to the program.
func (e *embedded) key(k tea.Key) {
	e.term.SendKey(uv.KeyPressEvent{Text: k.Text, Mod: uv.KeyMod(k.Mod), Code: k.Code, ShiftedCode: k.ShiftedCode, BaseCode: k.BaseCode, IsRepeat: k.IsRepeat})
}

// mouse sends a mouse event to the program. The position is relative to the area.
func (e *embedded) mouse(msg tea.MouseMsg, origin image.Point) {
	v := msg.Mouse()
	m := uv.Mouse{X: v.X - origin.X, Y: v.Y - origin.Y, Button: uv.MouseButton(v.Button), Mod: uv.KeyMod(v.Mod)}
	switch msg.(type) {
	case tea.MouseClickMsg:
		e.term.SendMouse(uv.MouseClickEvent(m))
	case tea.MouseReleaseMsg:
		e.term.SendMouse(uv.MouseReleaseEvent(m))
	case tea.MouseWheelMsg:
		e.term.SendMouse(uv.MouseWheelEvent(m))
	case tea.MouseMotionMsg:
		e.term.SendMouse(uv.MouseMotionEvent(m))
	}
}

// draw paints the screen of the program in the area.
func (c *canvas) embedded(a rect) {
	e := c.model.embed
	for y := 0; y < min(a.Height, e.size.Y); y++ {
		for x := 0; x < min(a.Width, e.size.X); x++ {
			cell := e.term.CellAt(x, y)
			if cell == nil {
				cell = &uv.EmptyCell
			}
			c.SetCell(a.X+x, a.Y+y, cell)
		}
	}
	c.cursor = nil
	if p := e.term.CursorPosition(); !e.term.CursorHidden() && p.X < a.Width && p.Y < a.Height {
		c.cursor = tea.NewCursor(a.X+p.X, a.Y+p.Y)
	}
}
