package main

import (
	"image/color"
	"strings"
	"testing"

	tea "charm.land/bubbletea/v2"
	uv "github.com/charmbracelet/ultraviolet"
	"github.com/charmbracelet/x/ansi"
)

func TestView(t *testing.T) {
	for _, size := range [][2]int{{1, 1}, {32, 10}, {100, 30}} {
		m := model{width: size[0], height: size[1]}
		m.state.Project = "project\x1b]52;c;bad\x07"
		m.state.Tabs = []string{"a", "世界", "last.txt"}
		m.state.Active = 2
		m.state.Overlay = &dialog{Kind: "picker", Title: "Command palette", Query: "dup", Rows: [][2]string{{"Duplicate line", "Alt+Shift+Down"}}}
		v := m.View()
		if !v.AltScreen || !v.ReportFocus || v.MouseMode != tea.MouseModeAllMotion || strings.Contains(v.Content, "\x1b]52;") {
			t.Fatal("terminal modes or unsafe text")
		}
		lines := strings.Split(v.Content, "\n")
		if len(lines) != m.height {
			t.Fatalf("got %d rows", len(lines))
		}
		for _, line := range lines {
			if ansi.StringWidth(line) > m.width {
				t.Fatalf("row too wide %q", line)
			}
		}
		if m.width == 100 && !strings.Contains(ansi.Strip(lines[4]), "Duplicate line") {
			t.Fatal("missing result")
		}
	}
}

func TestWheel(t *testing.T) {
	var m model
	if n := m.scroll(3); n != 1 {
		t.Fatalf("first frame moved %d rows", n)
	}
	if n := m.scroll(-3); n != -1 {
		t.Fatal("old scroll continued after reversal")
	}
	if m.scroll(0)+m.scroll(0) != -2 || m.pending != 0 {
		t.Fatal("wheel did not settle")
	}
}

func TestButtonRelease(t *testing.T) {
	m := model{width: 100, height: 30}
	m.View()
	click := tea.MouseClickMsg{X: 98, Y: 0, Button: tea.MouseLeft}
	if m.mouse(click) != ctrl("q") || m.mouse(tea.MouseReleaseMsg(click)).Kind != "" {
		t.Fatal("only the press should reach the editor")
	}
}

func TestActiveTabStaysVisible(t *testing.T) {
	m := model{width: 34, height: 12}
	m.state.Column.Width = 34
	m.state.Tabs = []string{"  very-long-first-name.txt  ", "  世界.md  ", "  current.txt ✕  "}
	m.state.Active = 2
	row := strings.Split(ansi.Strip(m.View().Content), "\n")[1]
	if !strings.Contains(row, "current.txt ✕") {
		t.Fatalf("active tab missing from %q", row)
	}
}

func TestSelectionKeepsTextVisible(t *testing.T) {
	gray := ink{ansi.BasicColor(8)}
	c := canvas{model: &model{width: 3}, Buffer: uv.NewBuffer(3, 1)}
	c.put(0, 0, 3, "msg", gray, gray, 0)
	if s := c.CellAt(0, 0).Style; s.Fg == s.Bg {
		t.Fatal("the terminal theme hides selected text")
	}
}

func TestToolbarAndPaneIcons(t *testing.T) {
	for _, icons := range []bool{true, false} {
		for _, width := range []int{44, 100} {
			for _, item := range []struct {
				icon, title, kind string
				action            event
			}{
				{"\uf013", "Settings", "settings", event{Kind: "settings"}},
				{"\uf120", "Command palette", "picker", ctrl("k")},
			} {
				m := model{width: width, height: 24}
				m.state.Icons = icons
				top := strings.Split(ansi.Strip(m.View().Content), "\n")[0]
				if strings.Contains(top, item.icon) != icons {
					t.Fatalf("toolbar icons %t: %q", icons, top)
				}
				if icons {
					x := ansi.StringWidth(strings.Split(top, item.icon)[0])
					if m.mouse(tea.MouseClickMsg{X: x, Y: 0, Button: tea.MouseLeft}) != item.action {
						t.Fatalf("wrong action for %s", item.title)
					}
				}
				m.state.Overlay = &dialog{Kind: item.kind, Title: item.title, Rows: [][2]string{{"Theme", "terminal"}}}
				m.cached = nil
				lines := strings.Split(ansi.Strip(m.View().Content), "\n")
				title := lines[m.popup.Min.Y]
				if strings.Contains(title, item.icon) != icons || !strings.Contains(title, item.title) {
					t.Fatalf("pane title %q", title)
				}
				if item.kind == "settings" && (m.popup.Min.Y < 2 || m.popup.Dx() >= width || m.cached.Cursor != nil) {
					t.Fatal("settings must float above the editor")
				}
			}
		}
	}
}

func screen(m *model) []string {
	m.cached = nil
	return strings.Split(ansi.Strip(m.View().Content), "\n")
}

func TestToolbarHasOnlyIcons(t *testing.T) {
	m := model{width: 120, height: 24}
	m.state.Icons = true
	if top := screen(&m)[0]; strings.Contains(top, "Settings") || strings.Contains(top, "Commands") {
		t.Fatalf("toolbar has words: %q", top)
	}
}

func TestBarsHaveSpace(t *testing.T) {
	m := model{width: 100, height: 24}
	m.state.Pad = 1
	m.state.Column = rect{Width: 100}
	m.state.Tabs = []string{"  a.md  "}
	m.state.Path = "a.md"
	m.state.Project = "proj"
	lines := screen(&m)
	if strings.TrimSpace(lines[1]) != "" || !strings.Contains(lines[2], "a.md") || !strings.Contains(lines[3], "a.md") {
		t.Fatalf("rows: %q", lines[:4])
	}
}

func TestMarkdownToggle(t *testing.T) {
	m := model{width: 100, height: 24}
	m.state.Markdown, m.state.Path = true, "notes.md"
	m.state.Column = rect{Width: 100}
	m.state.Pad = 1
	row := screen(&m)[3]
	if !strings.Contains(row, "Write") || !strings.Contains(row, "Read") {
		t.Fatalf("no toggle in %q", row)
	}
	x := ansi.StringWidth(strings.Split(row, "Read")[0])
	if e := m.mouse(tea.MouseClickMsg{X: x, Y: 3, Button: tea.MouseLeft}); e.Kind != "read" {
		t.Fatalf("Read sent %+v", e)
	}
	m.state.Markdown = false
	if strings.Contains(screen(&m)[3], "Write") {
		t.Fatal("toggle on a file that is not Markdown")
	}
}

func TestRightClick(t *testing.T) {
	m := model{width: 100, height: 24}
	m.state.Column = rect{Width: 100}
	m.state.Tabs = []string{"  one  ", "  two  "}
	m.View()
	right := func(x, y int) event { return m.mouse(tea.MouseClickMsg{X: x, Y: y, Button: tea.MouseRight}) }
	if e := right(10, 1); e.Kind != "tabmenu" || e.Index != 1 || e.X != 10 {
		t.Fatalf("tab: %+v", e)
	}
	if e := right(40, 10); e.Kind != "context" || e.X != 40 || e.Y != 10 {
		t.Fatalf("editor: %+v", e)
	}
	m.state.Overlay = &dialog{Kind: "menu"}
	if e := right(40, 10); e.Text != "esc" {
		t.Fatalf("menu stays open: %+v", e)
	}
}

func TestMenuPlacement(t *testing.T) {
	rows := [][2]string{{"Copy", "Ctrl+C"}, {"Paste", "Ctrl+V"}}
	m := model{width: 100, height: 24}
	m.state.Overlay = &dialog{Kind: "menu", Rows: rows, X: 98, Y: 22}
	lines := screen(&m)
	if m.popup.Max.X > 100 || m.popup.Max.Y > 24 || !strings.Contains(lines[m.popup.Min.Y+1], "Copy") {
		t.Fatalf("menu leaves the screen: %v", m.popup)
	}
	// The run menu opens below the run button.
	m = model{width: 100, height: 24}
	m.state.Target = "cargo run"
	m.state.Overlay = &dialog{Kind: "menu", Rows: rows, X: -1, Y: -1}
	top := screen(&m)[0]
	if at := ansi.StringWidth(strings.Split(top, "cargo run")[0]) - 1; m.popup.Min.Y != 1 || m.popup.Min.X != at {
		t.Fatalf("menu is not below the run button: %v", m.popup)
	}
}

func rgb(r, g, b uint8) ink { return ink{color.RGBA{r, g, b, 255}} }

func TestActiveTabIsAPill(t *testing.T) {
	for _, icons := range []bool{true, false} {
		m := model{width: 60, height: 24}
		m.state.Icons = icons
		m.state.Column = rect{Width: 60}
		m.state.Tabs = []string{"  a.txt ✕  ", "  b.txt  "}
		m.state.Theme.BarBg, m.state.Theme.TabActiveBg, m.state.Theme.TabActiveFg = rgb(10, 10, 10), rgb(60, 60, 90), rgb(255, 255, 255)
		row := screen(&m)[1]
		pill := strings.Count(row, "\ue0b6") == 1 && strings.Count(row, "\ue0b4") == 1
		if pill != icons || !strings.Contains(row, "a.txt ✕") || !strings.Contains(row, "b.txt") {
			t.Fatalf("icons %t: %q", icons, row)
		}
	}
}

func TestSidebarHasAGroupLabel(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Project = "proj"
	m.state.Column = rect{X: 20, Width: 40}
	m.state.Side = rect{X: 0, Y: 3, Width: 20, Height: 10}
	head := ansi.Cut(screen(&m)[1], 0, 20)
	if !strings.Contains(head, "files") || !strings.Contains(head, "proj") || strings.Index(head, "files") > strings.Index(head, "proj") {
		t.Fatalf("sidebar header %q", head)
	}
}

func TestSoftLayersHaveNoDivider(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Column = rect{X: 20, Width: 40}
	m.state.Side = rect{X: 0, Y: 3, Width: 20, Height: 10}
	m.state.Theme.Bg, m.state.Theme.SideBg = rgb(30, 30, 30), rgb(20, 20, 20)
	if strings.Contains(strings.Join(screen(&m), "\n"), "│") {
		t.Fatal("two different backgrounds need no line")
	}
	m.state.Theme.SideBg = m.state.Theme.Bg
	if !strings.Contains(strings.Join(screen(&m), "\n"), "│") {
		t.Fatal("the same background needs a line")
	}
}

func TestFrameSurroundsTheContent(t *testing.T) {
	m := model{width: 40, height: 20}
	m.state.Pad = 1
	m.state.Column = rect{X: 1, Width: 38}
	rows := screen(&m)
	if strings.ContainsAny(strings.Join(rows, ""), "╭╮╰╯") {
		t.Fatal("no frame is the default")
	}
	m.state.Frame = true
	rows = screen(&m)
	last := len(rows) - 1
	if !strings.HasPrefix(rows[1], "╭─") || !strings.HasSuffix(rows[1], "─╮") || !strings.HasPrefix(rows[last-1], "╰─") || !strings.HasSuffix(rows[last-1], "─╯") {
		t.Fatalf("corners: %q %q", rows[1], rows[last-1])
	}
	for _, y := range []int{2, 10, last - 2} {
		if !strings.HasPrefix(rows[y], "│") || !strings.HasSuffix(rows[y], "│") {
			t.Fatalf("row %d: %q", y, rows[y])
		}
	}
}
