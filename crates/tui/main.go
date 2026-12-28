package main

import "C"

import (
	"bufio"
	"encoding/json"
	"fmt"
	"image"
	"io"
	"os"
	"os/exec"
	"strings"
	"time"

	tea "charm.land/bubbletea/v2"
	"github.com/charmbracelet/colorprofile"
)

func main() {}

//export RunZein
func RunZein(fd C.int) C.int {
	channel := os.NewFile(uintptr(fd), "editor")
	defer channel.Close()
	m := &model{send: json.NewEncoder(channel), receive: json.NewDecoder(channel), hover: image.Pt(-1, -1)}
	opts := []tea.ProgramOption{tea.WithFPS(120)}
	if os.Getenv("NO_COLOR") == "" {
		opts = append(opts, tea.WithColorProfile(colorprofile.TrueColor))
	}
	prog := tea.NewProgram(m, opts...)
	m.prog = prog
	_, err := prog.Run()
	if err == nil {
		err = m.err
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		return 1
	}
	return 0
}

type event struct {
	Kind, Text         string
	X, Y, Index, Delta int
	Ctrl, Alt, Shift   bool
}

type zone struct {
	image.Rectangle
	action event
}

type model struct {
	send          *json.Encoder
	receive       *json.Decoder
	err           error
	width, height int
	state         snapshot
	zones         []zone
	popup         image.Rectangle
	hover         image.Point
	wheel         image.Point
	pending       int
	dragging      bool
	wake          time.Time
	cached        *tea.View
	cell          image.Point
	terminalBg    ink
	tint          bool
	prog          *tea.Program
	embed         *embedded
}

func (m *model) Init() tea.Cmd { return tea.RequestImageSupport }

type tick time.Time

func (m *model) Update(msg tea.Msg) (tea.Model, tea.Cmd) {
	var e event
	if m.err != nil || m.state.Quit {
		m.stopEmbed()
		return m, tea.Quit
	}
	if m.embed != nil {
		switch v := msg.(type) {
		case embedDraw:
			m.cached = nil
			return m, nil
		case embedEnd:
			if v.embedded != m.embed {
				return m, nil
			}
			m.stopEmbed()
			return m.Update(tea.FocusMsg{})
		case tea.KeyPressMsg:
			m.embed.key(tea.Key(v))
			return m, nil
		case tea.PasteMsg:
			m.embed.term.Paste(v.Content)
			return m, nil
		case tea.MouseMsg:
			if a := m.embedArea(); image.Pt(v.Mouse().X, v.Mouse().Y).In(a.bounds()) {
				m.embed.mouse(v, image.Pt(a.X, a.Y))
				return m, nil
			}
		}
	}
	switch v := msg.(type) {
	case tea.WindowSizeMsg:
		m.width, m.height = min(max(v.Width, 1), 4096), min(max(v.Height, 1), 2048)
		e = event{Kind: "resize", X: m.width, Y: m.height}
	case tea.KeyboardEnhancementsMsg:
		if v.Flags == 0 {
			return m, nil
		}
		e.Kind = "enhanced"
	case tea.ImageSupportMsg:
		m.cached, m.cell = nil, image.Point{}
		if v.Protocol == tea.ImageProtocolKitty || v.Protocol == tea.ImageProtocolITerm2 || v.Protocol == tea.ImageProtocolSixel {
			m.cell = image.Pt(v.CellWidth, v.CellHeight)
			if !m.tint && m.terminalBg.Color == nil {
				return m, tea.RequestBackgroundColor
			}
		}
		return m, nil
	case tea.BackgroundColorMsg:
		m.cached, m.terminalBg = nil, ink{v.Color}
		if !m.tint {
			return m, nil
		}
		e = event{Kind: "background", Text: v.String()}
	case tea.FocusMsg:
		e.Kind = "focus"
	case tea.PasteMsg:
		e = event{Kind: "paste", Text: v.Content}
	case tea.KeyPressMsg:
		e = event{Kind: "key", Text: tea.Key{Code: v.Code}.String(), Ctrl: v.Mod&tea.ModCtrl != 0, Alt: v.Mod&tea.ModAlt != 0, Shift: v.Mod&tea.ModShift != 0}
		if v.Text != "" && !e.Ctrl && !e.Alt {
			e = event{Kind: "text", Text: v.Text}
		}
	case tea.MouseMsg:
		e = m.mouse(v)
		if e.Kind == "" {
			return m, nil
		}
	case tick:
		if time.Time(v) != m.wake {
			return m, nil
		}
		m.wake = time.Time{}
		e.Kind = "tick"
		if m.pending != 0 {
			e = event{Kind: "scroll", X: m.wheel.X, Y: m.wheel.Y, Delta: m.scroll(0)}
		}
	default:
		return m, nil
	}
	if e.Kind == "write" {
		// The user clicked Write while the reader runs: close the reader and show the editor again.
		m.stopEmbed()
		return m, nil
	}
	if e.Kind != "scroll" && e.Kind != "tick" {
		m.pending = 0
	}
	var next snapshot
	m.err = m.send.Encode(e)
	if m.err == nil {
		m.err = m.receive.Decode(&next)
	}
	if m.err != nil {
		return m, tea.Quit
	}
	if next.Quit {
		m.state.Quit = true
		return m, tea.Quit
	}
	m.state = next
	m.cached = nil
	if m.embed != nil {
		if next.Active != m.embed.tab || next.Menu != nil || len(next.Panes) == 0 {
			m.stopEmbed()
		} else {
			m.embed.resize(m.embedArea())
		}
	}
	var commands []tea.Cmd
	if next.Probe {
		m.tint = true
		commands = append(commands, tea.RequestBackgroundColor)
	}
	if next.Copy != "" {
		commands = append(commands, tea.SetClipboard(next.Copy))
	}
	if r := next.Run; r != nil && r.Embed && m.embed == nil && len(next.Panes) > 0 {
		e, err := startEmbedded(m.prog.Send, runCommand(r.Program, r.Args, r.Env, r.Dir), m.embedArea(), next.Active)
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
		} else {
			m.embed = e
		}
	} else if r != nil {
		cmd, back := runCommand(r.Program, r.Args, r.Env, r.Dir), func(error) tea.Msg { return tea.FocusMsg{} }
		if r.Pause {
			commands = append(commands, tea.Exec(&target{cmd}, back))
		} else {
			commands = append(commands, tea.ExecProcess(cmd, back))
		}
	}
	wait := next.Wait
	if m.pending != 0 && (wait == 0 || wait > 14) {
		wait = 14
	}
	if wait > 0 {
		d := time.Duration(wait) * time.Millisecond
		deadline := time.Now().Add(d)
		if m.wake.IsZero() || deadline.Before(m.wake) {
			m.wake = deadline
			commands = append(commands, tea.Tick(d, func(time.Time) tea.Msg { return tick(deadline) }))
		}
	}
	return m, tea.Batch(commands...)
}

func (m *model) embedArea() rect {
	if len(m.state.Panes) == 0 {
		return rect{}
	}
	return m.state.Panes[0].Area
}

func (m *model) stopEmbed() {
	if m.embed != nil {
		m.embed.close()
		m.embed, m.cached = nil, nil
	}
}

// Move one row at first. A fast wheel can move more rows per frame.
func (m *model) scroll(delta int) int {
	if delta*m.pending < 0 {
		m.pending = 0
	}
	m.pending += delta
	step := m.pending / 3
	if step == 0 {
		step = max(-1, min(1, m.pending))
	}
	m.pending -= step
	return step
}

func (m *model) hit(p image.Point) event {
	for _, z := range m.zones {
		if p.In(z.Rectangle) {
			return z.action
		}
	}
	return event{}
}

func (m *model) mouse(msg tea.MouseMsg) event {
	v := msg.Mouse()
	p := image.Pt(v.X, v.Y)
	if v.X < 0 || v.Y < 0 || v.X >= m.width || v.Y >= m.height {
		return event{}
	}
	hit := m.hit(p)
	e := event{X: v.X, Y: v.Y}
	overlay := m.state.Overlay
	switch msg.(type) {
	case tea.MouseWheelMsg:
		if v.Button != tea.MouseWheelUp && v.Button != tea.MouseWheelDown {
			return event{}
		}
		e.Kind = "scroll"
		e.Delta = 1
		if v.Button == tea.MouseWheelUp {
			e.Delta = -1
		}
		if overlay != nil {
			if overlay.Kind != "picker" && overlay.Kind != "complete" && overlay.Kind != "settings" && overlay.Kind != "source" {
				return event{}
			}
		} else if m.state.Menu == nil {
			m.wheel = p
			e.Delta = m.scroll(3 * e.Delta)
		}
	case tea.MouseMotionMsg:
		if v.Button == tea.MouseLeft {
			if m.dragging && overlay == nil && m.state.Menu == nil {
				e.Kind = "drag"
			}
		} else {
			before := m.hit(m.hover)
			side := m.state.Side.bounds()
			if hit != before || (p.Y != m.hover.Y || p.In(side) != m.hover.In(side)) && (p.In(side) || m.hover.In(side)) {
				m.cached = nil
			}
			m.hover = p
			if hit.Kind == "choose" && hit != before {
				hit.Kind = "select"
				return hit
			}
		}
	case tea.MouseClickMsg:
		if v.Button == tea.MouseRight {
			switch {
			case overlay != nil:
				if overlay.Kind == "bar" {
					return event{}
				}
				return event{Kind: "key", Text: "esc"}
			case m.state.Menu != nil:
				return event{}
			case hit.Kind == "tab":
				hit.Kind, hit.X, hit.Y = "tabmenu", v.X, v.Y
				return hit
			}
			e.Kind = "context"
			return e
		}
		if v.Button != tea.MouseLeft {
			return event{}
		}
		if hit.Kind != "" {
			return hit
		}
		if overlay != nil {
			if !p.In(m.popup) && overlay.Kind != "bar" {
				return event{Kind: "key", Text: "esc"}
			}
		} else if m.state.Menu == nil {
			m.dragging = true
			e.Kind = "down"
		}
	case tea.MouseReleaseMsg:
		if m.dragging && v.Button == tea.MouseLeft {
			m.dragging = false
			e.Kind = "up"
		}
	}
	return e
}

// runCommand makes the command of a run target. The variables come on top of the environment of the editor.
func runCommand(program string, args, env []string, dir string) *exec.Cmd {
	cmd := exec.Command(program, args...)
	if len(env) > 0 {
		cmd.Env = append(os.Environ(), env...)
	}
	cmd.Dir = dir
	return cmd
}

type target struct{ *exec.Cmd }

func (t *target) SetStdin(r io.Reader)  { t.Stdin = r }
func (t *target) SetStdout(w io.Writer) { t.Stdout = w }
func (t *target) SetStderr(w io.Writer) { t.Stderr = w }
func (t *target) Run() error {
	fmt.Fprintln(t.Stdout, "$", clean(strings.Join(t.Args, " ")))
	if err := t.Cmd.Run(); err != nil {
		fmt.Fprintln(t.Stderr, err)
	}
	fmt.Fprintln(t.Stdout, "Press Enter to go back to Zein.")
	_, err := bufio.NewReader(t.Stdin).ReadString('\n')
	return err
}
