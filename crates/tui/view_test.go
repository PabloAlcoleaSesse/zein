package main

import (
	"image"
	"image/color"
	"os/exec"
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
		if !strings.Contains(raw, "▐") || !strings.Contains(raw, "▌") || strings.ContainsAny(raw, "\ue0b6\ue0b4") || !strings.Contains(raw, tc.code) {
			t.Fatalf("%s: %q", tc.name, raw)
		}
	}
}

func TestSidebarProjectNameFocusesTheFiles(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Project = "proj"
	m.state.Column = rect{X: 20, Width: 40}
	m.state.Side = rect{X: 0, Y: 3, Width: 20, Height: 10}
	head := ansi.Cut(screen(&m)[1], 0, 20)
	if !strings.HasPrefix(head, " proj ") || strings.Contains(head, "files") {
		t.Fatalf("sidebar header %q", head)
	}
	if e := m.mouse(tea.MouseClickMsg{X: 2, Y: 1, Button: tea.MouseLeft}); e != ctrl("e") {
		t.Fatalf("focus sidebar: %+v", e)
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

func TestPillsHaveSmoothCorners(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Pad, m.state.Icons = 1, true
	m.state.Project = "project"
	m.state.Side = rect{Y: 5, Width: 20}
	m.state.Column = rect{X: 21, Width: 39}
	m.state.Theme.BarBg, m.state.Theme.SideBg = rgb(10, 10, 10), rgb(20, 20, 20)
	m.state.Theme.TabActiveBg = rgb(60, 60, 90)
	m.state.Tabs = []string{"  a.txt ✕  ", "  b.txt ✕  "}
	row := screen(&m)[3]
	if !strings.HasPrefix(row, "\ue0b6 project") || ansi.Cut(row, 18, 20) != "+\ue0b4" || ansi.Cut(row, 22, 33) != "\ue0b6 a.txt ✕ \ue0b4" {
		t.Fatalf("pills: %q", row)
	}
	if e := m.mouse(tea.MouseClickMsg{X: 18, Y: 3, Button: tea.MouseLeft}); !e.Alt || e.Text != "n" {
		t.Fatalf("new file: %+v", e)
	}
	if e := m.mouse(tea.MouseClickMsg{X: 30, Y: 3, Button: tea.MouseLeft}); e != ctrl("w") {
		t.Fatalf("close tab: %+v", e)
	}
	m.hover.X, m.hover.Y = 25, 3
	m.state.Theme.Selection = rgb(70, 70, 70)
	c := canvas{model: &m, Buffer: uv.NewBuffer(m.width, m.height), theme: m.state.Theme}
	c.chrome()
	if c.CellAt(22, 3).Style.Fg != c.Selection.Color || c.CellAt(32, 3).Style.Fg != c.Selection.Color {
		t.Fatal("the ends must match the tab when the mouse is over it")
	}
}

func TestPillCornersUseQuarterHeightCurves(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Pad, m.state.Icons = 1, true
	m.state.Side = rect{Y: 5, Width: 20}
	m.state.Column = rect{X: 21, Width: 39}
	m.state.Theme.BarBg, m.state.Theme.SideBg = rgb(10, 10, 10), rgb(20, 20, 20)
	m.state.Theme.TabActiveBg = ink{ansi.BasicColor(6)}
	m.state.Tabs = []string{"  a.txt ✕  "}
	m.View()
	m.Update(tea.ImageSupportMsg{Protocol: tea.ImageProtocolKitty, CellWidth: 10, CellHeight: 20})
	v := m.View()
	if len(v.Images) != 4 {
		t.Fatalf("got %d ends", len(v.Images))
	}
	for _, end := range v.Images {
		x := 0
		if end.X == 19 || end.X == 32 {
			x = 9
		}
		alpha := func(y int) uint32 {
			_, _, _, a := end.Image.At(x, y).RGBA()
			return a
		}
		if end.Y != 3 || end.Width != 1 || end.Height != 1 || alpha(0) != 65535 || alpha(19) != 65535 || alpha(5) != 0 || alpha(14) != 0 {
			t.Fatalf("the corner at %d must leave a straight middle", end.X)
		}
		if alpha(3) == 0 || alpha(3) == 65535 {
			t.Fatal("the curve needs a smooth edge")
		}
	}
	m.state.Overlay = &dialog{Kind: "menu", X: 20, Y: 2, Rows: [][2]string{{"Close", ""}}}
	screen(&m)
	for _, end := range m.cached.Images {
		if end.X == 22 {
			t.Fatal("the corner covers the menu")
		}
	}
}

func TestPillCornersKeepTheTerminalPalette(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Icons = true
	m.state.Tabs = []string{"  a.txt ✕  "}
	m.state.Column = rect{Width: 60}
	// A user can switch to the terminal theme after the graphics check.
	m.state.Theme.BarBg = rgb(10, 10, 10)
	_, cmd := m.Update(tea.ImageSupportMsg{Protocol: tea.ImageProtocolKitty, CellWidth: 10, CellHeight: 20})
	if cmd == nil {
		t.Fatal("the corners need the terminal background colour")
	}
	m.Update(tea.BackgroundColorMsg{Color: rgb(17, 26, 39).Color})
	m.state.Theme = theme{TabActiveBg: ink{ansi.BasicColor(6)}}
	v := m.View()
	if len(v.Images) != 2 || !strings.Contains(v.Content, "46m") {
		t.Fatalf("the tab lost its palette colour: %q", v.Content)
	}
	if r, _, _, _ := v.Images[0].Image.At(0, 0).RGBA(); r != 17*257 {
		t.Fatal("the corner must match the terminal background")
	}
}

func TestFramesAroundFilesAndEditor(t *testing.T) {
	m := model{width: 60, height: 20}
	m.state.Pad = 1
	m.state.Column = rect{X: 1, Width: 58}
	if strings.ContainsAny(strings.Join(screen(&m), ""), "╭╮╰╯") {
		t.Fatal("no frame is the default")
	}
	m.state.Frame = true
	for _, panes := range [][2]rect{
		{{X: 1, Width: 18}, {X: 21, Width: 38}},
		{{X: 41, Width: 18}, {X: 1, Width: 38}},
		{{}, {X: 1, Width: 58}},
	} {
		m.state.Side, m.state.Column = panes[0], panes[1]
		rows := screen(&m)
		for _, pane := range panes {
			if pane.Width == 0 {
				continue
			}
			left, end := pane.X-1, pane.X+pane.Width+1
			rule := strings.Repeat("─", pane.Width)
			if ansi.Cut(rows[2], left, end) != "╭"+rule+"╮" || ansi.Cut(rows[18], left, end) != "╰"+rule+"╯" {
				t.Fatalf("corners: %q %q", rows[2], rows[18])
			}
			for _, y := range []int{3, 10, 17} {
				if ansi.Cut(rows[y], left, left+1) != "│" || ansi.Cut(rows[y], end-1, end) != "│" {
					t.Fatalf("row %d: %q", y, rows[y])
				}
			}
		}
	}
}

func TestSidebarHeaderIsItsOwnChip(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Pad = 1
	m.state.Project = "proj"
	m.state.Column = rect{X: 20, Width: 40}
	m.state.Side = rect{X: 0, Y: 5, Width: 20, Height: 10}
	m.state.Theme.BarBg, m.state.Theme.SideBg = rgb(10, 10, 10), rgb(20, 20, 20)
	c := canvas{model: &m, Buffer: uv.NewBuffer(m.width, m.height), theme: m.state.Theme}
	c.chrome()
	for x := range m.state.Side.Width {
		want := c.BarBg
		if x == 0 || x == m.state.Side.Width-1 {
			want = c.SideBg
		}
		if c.CellAt(x, 3).Style.Bg != want.Color {
			t.Fatalf("wrong header colour at column %d", x)
		}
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

func sourceModel() *model {
	m := &model{width: 100, height: 20}
	m.state.Overlay = &dialog{
		Kind: "source", Title: "Source control   main", RowsCount: 16, Count: 3,
		List: []srcRow{
			{Kind: "head", Text: "Staged (1)"},
			{Kind: "file", Status: "M", Text: "src/a.rs", Staged: true, Selected: true, Index: 1},
			{Kind: "head", Text: "Changes (1)"},
			{Kind: "file", Status: "U", Text: "new.txt", Index: 3},
		},
		Diff:      []string{"diff --git a/src/a.rs b/src/a.rs", "@@ -1 +1 @@", "-old", "+new"},
		DiffTitle: "src/a.rs  (staged)", Query: "feat: x", Field: 1,
	}
	return m
}

func TestSourceViewShowsTheListTheDiffAndTheMessage(t *testing.T) {
	m := sourceModel()
	rows := screen(m)
	all := strings.Join(rows, "\n")
	for _, want := range []string{"Source control   main", "Changes", "Graph", "Staged (1)", "src/a.rs", "new.txt", "src/a.rs  (staged)", "-old", "+new", "feat: x"} {
		if !strings.Contains(all, want) {
			t.Fatalf("missing %q:\n%s", want, all)
		}
	}
	if !strings.Contains(rows[len(rows)-3], "feat: x") {
		t.Fatalf("the message box is the third row from the bottom: %q", rows[len(rows)-3])
	}
}

func TestSourceViewColoursTheDiffLines(t *testing.T) {
	m := sourceModel()
	th := &m.state.Theme
	th.GitAdded, th.Error = rgb(1, 200, 1), rgb(200, 1, 1)
	raw := m.View().Content
	for _, want := range []string{"38;2;1;200;1", "38;2;200;1;1"} {
		if !strings.Contains(raw, want) {
			t.Fatalf("no colour %s", want)
		}
	}
}

func TestSourceViewClicksSelectToggleAndCommit(t *testing.T) {
	m := sourceModel()
	screen(m)
	var at = func(text string) image.Point {
		for y, r := range strings.Split(ansi.Strip(m.View().Content), "\n") {
			if x := strings.Index(r, text); x >= 0 {
				return image.Pt(x, y)
			}
		}
		t.Fatalf("no %q", text)
		return image.Point{}
	}
	if e := m.hit(at("new.txt")); e.Kind != "source" || e.Text != "row" || e.Index != 3 {
		t.Fatalf("row: %+v", e)
	}
	row := at("new.txt")
	if e := m.hit(image.Pt(1, row.Y)); e.Text != "toggle" || e.Index != 3 {
		t.Fatalf("toggle: %+v", e)
	}
	if e := m.hit(at("Graph")); e.Text != "view" || e.Index != 1 {
		t.Fatalf("view: %+v", e)
	}
	if e := m.hit(at("Commit")); e.Text != "commit" {
		t.Fatalf("commit: %+v", e)
	}
	if e := m.hit(at("feat: x")); e.Text != "message" {
		t.Fatalf("message: %+v", e)
	}
}

func TestSourceViewShowsTheGraph(t *testing.T) {
	m := sourceModel()
	d := m.state.Overlay
	d.ShowGraph = true
	d.Graph = []graphRow{
		{Graph: "* ", Hash: "abc1234", Refs: "HEAD -> main", Subject: "feat: two", Author: "Ana", When: "2 hours ago"},
		{Graph: "* ", Hash: "def5678", Subject: "feat: one", Author: "Ana", When: "3 hours ago"},
	}
	all := strings.Join(screen(m), "\n")
	for _, want := range []string{"* abc1234", "HEAD -> main", "feat: two", "def5678", "3 hours ago"} {
		if !strings.Contains(all, want) {
			t.Fatalf("missing %q:\n%s", want, all)
		}
	}
	if strings.Contains(all, "+new") {
		t.Fatal("the diff is hidden in the graph view")
	}
}

func TestSidebarHeaderUsesTheSideTitleAndHasASwitch(t *testing.T) {
	m := model{width: 60, height: 24}
	m.state.Pad = 1
	m.state.Column = rect{X: 31, Width: 28}
	m.state.Side = rect{Width: 30, Height: 10, Y: 5}
	m.state.Project, m.state.SideTitle = "proj", "Changes main"
	rows := screen(&m)
	if !strings.Contains(rows[3], "Changes main") || strings.Contains(rows[3], "proj") || !strings.Contains(rows[3], "±") {
		t.Fatalf("header: %q", rows[3])
	}
}

func TestCompletionPopupDoesNotCoverTheCursorLine(t *testing.T) {
	rows := make([][2]string, 12)
	for i := range rows {
		rows[i] = [2]string{"item", "fn()"}
	}
	m := model{width: 80, height: 24}
	cursor := [2]int{20, 12}
	m.state.Panes = []pane{{Area: rect{X: 0, Y: 2, Width: 80, Height: 21}, Cursor: &cursor}}
	m.state.Overlay = &dialog{Kind: "complete", Rows: rows}
	screen(&m)
	if m.popup.Min.Y <= cursor[1] && cursor[1] < m.popup.Max.Y {
		t.Fatalf("completion popup %v covers cursor row %d", m.popup, cursor[1])
	}
}

func TestSettingsDialogCanHaveItsOwnSubtitleAndHint(t *testing.T) {
	show := func(d *dialog) string {
		m := model{width: 100, height: 30}
		m.state.Overlay = d
		return ansi.Strip(m.View().Content)
	}
	rows := [][2]string{{"cargo run", "Detected"}}
	plain := show(&dialog{Kind: "settings", Title: "Settings", Rows: rows})
	if !strings.Contains(plain, "This session") || !strings.Contains(plain, "Enter Change") {
		t.Fatal("the default subtitle and hint must stay")
	}
	custom := show(&dialog{Kind: "settings", Title: "Run targets", Sub: "Project targets", Hint: "E Edit   N New", Rows: rows})
	if !strings.Contains(custom, "Project targets") || !strings.Contains(custom, "E Edit   N New") || strings.Contains(custom, "This session") {
		t.Fatalf("the dialog must show its own texts:\n%s", custom)
	}
}

func TestRunCommandHasTheEnvironmentAndTheFolder(t *testing.T) {
	cmd := runCommand("make", []string{"all"}, []string{"A=1"}, "/tmp")
	if cmd.Dir != "/tmp" || cmd.Args[0] != "make" || cmd.Args[1] != "all" {
		t.Fatalf("got %+v", cmd)
	}
	found := false
	for _, e := range cmd.Env {
		found = found || e == "A=1"
	}
	if !found || len(cmd.Env) < 2 {
		t.Fatal("the command must keep the environment and add the variables")
	}
	if plain := runCommand("make", nil, nil, ""); plain.Env != nil || plain.Dir != "" {
		t.Fatal("without variables and folder the command stays plain")
	}
}

func TestMarkdownToggleWhileReading(t *testing.T) {
	m := model{width: 100, height: 24}
	m.state.Markdown, m.state.Path = true, "notes.md"
	m.state.Column = rect{Width: 100}
	m.state.Pad = 1
	e, err := startEmbedded(func(tea.Msg) {}, exec.Command("sleep", "5"), rect{Width: 20, Height: 3}, 0)
	if err != nil {
		t.Fatal(err)
	}
	m.embed = e
	defer m.stopEmbed()
	row := screen(&m)[4]
	if !strings.Contains(row, "Write") || !strings.Contains(row, "Read") {
		t.Fatalf("no toggle in %q", row)
	}
	read := ansi.StringWidth(strings.Split(row, "Read")[0])
	write := ansi.StringWidth(strings.Split(row, "Write")[0])
	if ev := m.mouse(tea.MouseClickMsg{X: read, Y: 4, Button: tea.MouseLeft}); ev.Kind == "read" {
		t.Fatal("Read must not start the reader again while it runs")
	}
	if ev := m.mouse(tea.MouseClickMsg{X: write, Y: 4, Button: tea.MouseLeft}); ev.Kind != "write" {
		t.Fatalf("Write sent %+v", ev)
	}
}

func TestWriteClickLeavesTheReader(t *testing.T) {
	m := model{width: 100, height: 24}
	m.state.Markdown, m.state.Path = true, "notes.md"
	m.state.Column = rect{Width: 100}
	m.state.Pad = 1
	e, err := startEmbedded(func(tea.Msg) {}, exec.Command("sleep", "5"), rect{Width: 20, Height: 3}, 0)
	if err != nil {
		t.Fatal(err)
	}
	m.embed = e
	defer m.stopEmbed()
	row := screen(&m)[4]
	write := ansi.StringWidth(strings.Split(row, "Write")[0])
	m.Update(tea.MouseClickMsg{X: write, Y: 4, Button: tea.MouseLeft})
	if m.embed != nil {
		t.Fatal("a click on Write must close the reader")
	}
}
