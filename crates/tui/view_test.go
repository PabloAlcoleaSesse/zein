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
	if !strings.Contains(lines[1], "proj") || strings.TrimSpace(lines[0]+lines[2]) != "" || !strings.Contains(lines[3], "a.md") || !strings.Contains(lines[4], "a.md") {
		t.Fatalf("rows: %q", lines[:5])
	}
}

func TestMarkdownToggle(t *testing.T) {
	m := model{width: 100, height: 24}
	m.state.Markdown, m.state.Path = true, "notes.md"
	m.state.Column = rect{Width: 100}
	m.state.Pad = 1
	row := screen(&m)[4]
	if !strings.Contains(row, "Write") || !strings.Contains(row, "Read") {
		t.Fatalf("no toggle in %q", row)
	}
	x := ansi.StringWidth(strings.Split(row, "Read")[0])
	if e := m.mouse(tea.MouseClickMsg{X: x, Y: 4, Button: tea.MouseLeft}); e.Kind != "read" {
		t.Fatalf("Read sent %+v", e)
	}
	m.state.Markdown = false
	if strings.Contains(screen(&m)[4], "Write") {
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

func TestTabsKeepTheirPlace(t *testing.T) {
	m := model{width: 80, height: 12}
	m.state.Column = rect{Width: 80}
	m.state.Tabs = []string{"  a.rs  ✕  ", "  b.rs    "}
	at := func(active int) int {
		m.state.Active = active
		return strings.Index(screen(&m)[1], "b.rs")
	}
	if at(0) != at(1) || !strings.Contains(screen(&m)[1], "  ") {
		t.Fatal("a tab moved when the active tab changed")
	}
}

func TestSidebarGuidesAndPrompt(t *testing.T) {
	m := model{width: 80, height: 20}
	m.state.Project = "proj"
	m.state.Side = rect{Y: 2, Width: 20, Height: 10}
	m.state.Column = rect{X: 21, Width: 59}
	m.state.Files = append(m.state.Files, fileRow{Text: " child", Depth: 2})
	lines := screen(&m)
	if !strings.Contains(lines[1], "proj") || !strings.HasPrefix(lines[2], " │ │ child") {
		t.Fatalf("sidebar: %q %q", lines[1], lines[2])
	}
	m.state.Overlay = &dialog{Kind: "prompt", Title: "New file", Query: "abc", Hint: "Enter Create"}
	lines = screen(&m)
	if !strings.Contains(strings.Join(lines, "\n"), "› abc") || m.cached.Cursor == nil {
		t.Fatal("no floating prompt with a caret")
	}
}

func rgb(r, g, b uint8) ink { return ink{color.RGBA{r, g, b, 255}} }

func TestActiveTabIsASoftPill(t *testing.T) {
	for _, tc := range []struct {
		name          string
		tab, line, sl ink
		code          string
	}{
		{"tab colour", rgb(60, 60, 90), ink{}, ink{}, "48;2;60;60;90"},
		{"no tab colour: the line colour", ink{}, rgb(40, 40, 40), rgb(70, 70, 70), "48;2;40;40;40"},
		{"no tab and no line colour: selection", ink{}, ink{}, rgb(70, 70, 70), "48;2;70;70;70"},
	} {
		m := model{width: 60, height: 24}
		m.state.Column = rect{Width: 60}
		m.state.Tabs = []string{"  a.txt ✕  ", "  b.txt  "}
		th := &m.state.Theme
		th.BarBg, th.TabActiveBg, th.TabActiveFg, th.Line, th.Selection = rgb(10, 10, 10), tc.tab, rgb(255, 255, 255), tc.line, tc.sl
		raw := strings.Split(m.View().Content, "\n")[1]
		// Half blocks make a soft edge. They work in every font.
		if !strings.Contains(raw, "▐") || !strings.Contains(raw, "▌") || strings.ContainsAny(raw, "\ue0b6\ue0b4") || !strings.Contains(raw, tc.code) {
			t.Fatalf("%s: %q", tc.name, raw)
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

func TestFrameSurroundsTheEditorOnly(t *testing.T) {
	m := model{width: 40, height: 20}
	m.state.Pad = 1
	m.state.Side = rect{X: 0, Y: 5, Width: 10, Height: 12}
	m.state.Column = rect{X: 11, Y: 5, Width: 27} // the frame is at columns 10 and 38
	cell := func(row string, x int) string { return ansi.Cut(row, x, x+1) }
	rows := screen(&m)
	if strings.ContainsAny(strings.Join(rows, ""), "╭╮╰╯") {
		t.Fatal("no frame is the default")
	}
	m.state.Frame = true
	rows = screen(&m)
	bottom := m.height - 2
	if cell(rows[2], 10) != "╭" || cell(rows[2], 38) != "╮" || cell(rows[bottom], 10) != "╰" || cell(rows[bottom], 38) != "╯" {
		t.Fatalf("corners: %q %q", rows[2], rows[bottom])
	}
	for _, y := range []int{3, 10, bottom - 1} {
		if cell(rows[y], 10) != "│" || cell(rows[y], 38) != "│" {
			t.Fatalf("row %d: %q", y, rows[y])
		}
	}
	if strings.ContainsAny(ansi.Cut(rows[2], 0, 10), "╭─") || strings.ContainsAny(ansi.Cut(rows[bottom], 0, 10), "╰─") {
		t.Fatalf("the sidebar is outside the frame: %q", rows[2])
	}
}

func TestSidebarHeaderIsItsOwnChip(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Pad = 1
	m.state.Project = "proj"
	m.state.Column = rect{X: 20, Width: 40}
	m.state.Side = rect{X: 0, Y: 5, Width: 20, Height: 10}
	m.state.Theme.BarBg, m.state.Theme.SideBg = rgb(10, 10, 10), rgb(20, 20, 20)
	raw := strings.Split(m.View().Content, "\n")[3]
	head := ansi.Cut(raw, 0, 20)
	// A margin cell with the colour of the band, the chip with the bar colour, and a margin cell again.
	band, bar := "\x1b[48;2;20;20;20m ", "\x1b[48;2;10;10;10m"
	if !strings.HasPrefix(head, band+bar) || !strings.Contains(head, "+"+band+bar) {
		t.Fatalf("header %q", head)
	}
}

func TestPathLineStartsWhereTheTextStarts(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Pad = 1
	m.state.Path = "a.md"
	m.state.Column = rect{X: 10, Width: 50}
	line := struct {
		Mark, Number string
		Color, Fg    ink
		Current      bool
		Spans        []struct {
			Text  string
			Style struct {
				Fg, Underline                ink
				Bold, Dim, Selected, Reverse bool
			}
		}
	}{Mark: " ", Number: "  1  "}
	m.state.Panes = []pane{{Area: rect{X: 10, Y: 6, Width: 50, Height: 5}, Lines: append([]struct {
		Mark, Number string
		Color, Fg    ink
		Current      bool
		Spans        []struct {
			Text  string
			Style struct {
				Fg, Underline                ink
				Bold, Dim, Selected, Reverse bool
			}
		}
	}{}, line)}}
	row := screen(&m)[4]
	if at := strings.Index(row, "a.md"); at != 10+6 {
		t.Fatalf("path at column %d: %q", at, row)
	}
}
