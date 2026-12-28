package main

import (
	"encoding/json"
	"fmt"
	"image"
	"image/color"
	"math"
	"slices"
	"strings"
	"time"
	"unicode"

	tea "charm.land/bubbletea/v2"
	uv "github.com/charmbracelet/ultraviolet"
	"github.com/charmbracelet/x/ansi"
)

type ink struct{ color.Color }

func (i *ink) UnmarshalJSON(b []byte) error {
	switch b[0] {
	case 'n':
		i.Color = nil
	case '[':
		var rgb [3]uint8
		if err := json.Unmarshal(b, &rgb); err != nil {
			return err
		}
		i.Color = color.RGBA{rgb[0], rgb[1], rgb[2], 255}
	default:
		var n uint8
		if err := json.Unmarshal(b, &n); err != nil {
			return err
		}
		i.Color = ansi.BasicColor(n)
	}
	return nil
}

type theme struct {
	Fg, Bg, Accent, Gutter, Selection, Line, PopupBg, BarBg, SideBg, TabActiveFg, TabActiveBg, StatusFg, StatusBg, Dir, Error, Warning, GitAdded ink
}

type rect struct{ X, Y, Width, Height int }

func (r rect) bounds() image.Rectangle { return image.Rect(r.X, r.Y, r.X+r.Width, r.Y+r.Height) }

type pane struct {
	Area          rect
	Thumb, Cursor *[2]int
	Lines         []struct {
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
	}
}

type menu struct {
	Area                    rect
	Greeting, Detail, Query string
	Selected                int
	Rows                    []struct {
		Index                      int
		Title, Label, Detail, Mark string
		Color                      ink
		Folder                     bool
	}
}

type dialog struct {
	Kind, Title, Query, With, Hint string
	Sub                            string
	Lines                          []string
	Rows                           [][2]string
	Selected, Offset, Count, Field int
	X, Y                           int
	Replace, Bad, Busy             bool
	List                           []srcRow
	Diff                           []string
	DiffTitle                      string
	Graph                          []graphRow
	ShowGraph                      bool
	RowsCount                      int
}

// A row of the list in the commit view: a group name, or a changed file.
type srcRow struct {
	Kind, Status, Text string
	Staged, Selected   bool
	Index              int
}

type graphRow struct{ Graph, Hash, Refs, Subject, Author, When string }

type fileRow struct {
	Text       string
	Fg, IconFg ink
	Selected   bool
	Depth      int
}

type snapshot struct {
	Theme                                            theme
	Project, SideTitle, Target, Path, Branch, Note   string
	Lang, Lsp                                        string
	Icons, SidebarFocus, Blank, Dirty, Saving, Frame bool
	Markdown                                         bool
	Active, Line, Col, Errors, Warnings, Pad         int
	Tabs                                             []string
	Column, Side                                     rect
	Panes                                            []pane
	TabIcons                                         []ink
	Files                                            []fileRow
	Menu                                             *menu
	Overlay                                          *dialog
	Wait                                             int
	Quit, Probe                                      bool
	Copy                                             string
	Run                                              *struct {
		Program string
		Args    []string
		Pause   bool
		Embed   bool
		Env     []string
		Dir     string
	}
}

type canvas struct {
	*model
	*uv.Buffer
	theme
	cursor *tea.Cursor
	target image.Rectangle // the run button, where its menu opens
	images []tea.Image
}

func (m *model) View() tea.View {
	if m.cached != nil {
		return *m.cached
	}
	v := tea.View{AltScreen: true, ReportFocus: true, MouseMode: tea.MouseModeAllMotion}
	if m.width == 0 || m.height == 0 {
		return v
	}
	m.zones = m.zones[:0]
	c := canvas{model: m, Buffer: uv.NewBuffer(m.width, m.height), theme: m.state.Theme}
	if c.Bg.Color != nil {
		c.fill(c.Bounds(), c.Bg)
	}
	if menu := m.state.Menu; menu != nil {
		c.start(menu)
	} else {
		c.chrome()
		for i, p := range m.state.Panes {
			c.editor(p, i)
		}
		if m.state.Blank {
			c.welcome()
		}
		if m.embed != nil {
			c.embedded(m.embedArea())
		}
		c.status()
		if m.state.Frame {
			c.frame(m.state.Column)
			c.frame(m.state.Side)
		}
	}
	if d := m.state.Overlay; d != nil {
		m.zones = m.zones[:0]
		c.dialog(d)
	}
	v.Content = c.Render()
	v.Cursor = c.cursor
	v.Images = c.images
	m.cached = &v
	return v
}

// File names, messages and buffer text must never supply terminal commands.
func clean(s string) string {
	return strings.Map(func(r rune) rune {
		if unicode.IsControl(r) {
			return ' '
		}
		return r
	}, s)
}

// Rust reserves the border cells around each pane.
func (c *canvas) frame(a rect) {
	left, right, top, bottom := a.X-1, a.X+a.Width, 2*c.state.Pad, c.height-2 // the top edge is the blank row above the tabs
	if a.Width == 0 || left < 0 || right >= c.width || bottom-top < 3 {
		return
	}
	line := func(x, y int, s string) { c.put(x, y, x+1, s, c.Gutter, c.BarBg, 0) }
	for x := left + 1; x < right; x++ {
		line(x, top, "─")
		line(x, bottom, "─")
	}
	for y := top + 1; y < bottom; y++ {
		line(left, y, "│")
		line(right, y, "│")
	}
	line(left, top, "╭")
	line(right, top, "╮")
	line(left, bottom, "╰")
	line(right, bottom, "╯")
}

// Paint only the outside of the curve. The terminal keeps the fill colour under it.
type pillCorner struct {
	size  image.Point
	band  color.NRGBA
	right bool
}

func (p pillCorner) Bounds() image.Rectangle { return image.Rectangle{Max: p.size} }
func (p pillCorner) ColorModel() color.Model { return color.NRGBAModel }
func (p pillCorner) At(x, y int) color.Color {
	if p.right {
		x = p.size.X - 1 - x
	}
	y = min(y, p.size.Y-1-y)
	r := min(float64(p.size.X), float64(p.size.Y)/4)
	dx, dy := max(0, r-float64(x)-0.5), max(0, r-float64(y)-0.5)
	p.band.A = uint8(255 * min(1, max(0, math.Hypot(dx, dy)-r+0.5)))
	return p.band
}

func (c *canvas) pillEnds(start, row, end int, fill, band ink) {
	if band.Color == nil {
		band = c.Bg
	}
	if band.Color == nil {
		band = c.terminalBg
	}
	if c.cell.X > 0 && c.cell.Y > 0 && band.Color != nil {
		bg := color.NRGBAModel.Convert(band.Color).(color.NRGBA)
		for _, x := range []int{start, end - 1} {
			c.put(x, row, x+1, " ", fill, fill, 0)
			corner := pillCorner{c.cell, bg, x != start}
			c.images = append(c.images, tea.Image{Image: corner, X: x, Y: row, Width: 1, Height: 1, Fit: tea.FitStretch})
		}
		return
	}
	left, right := "▐", "▌"
	if c.state.Icons {
		left, right = "\ue0b6", "\ue0b4"
	}
	c.put(start, row, start+1, left, fill, band, 0)
	c.put(end-1, row, end, right, fill, band, 0)
}

// pillBg is the colour of the active tab. A theme without a tab colour uses the line colour, then the selection colour.
func (c *canvas) pillBg() ink {
	for _, k := range []ink{c.TabActiveBg, c.theme.Line, c.Selection} {
		if k.Color != nil {
			return k
		}
	}
	return ink{}
}

// layered is true when the sidebar has its own background. Then a line between it and the editor is not needed.
func (c *canvas) layered() bool {
	side, editor := c.SideBg.Color, c.Bg.Color
	if side == nil {
		return false
	}
	if editor == nil {
		return true
	}
	sr, sg, sb, _ := side.RGBA()
	er, eg, eb, _ := editor.RGBA()
	return sr != er || sg != eg || sb != eb
}

func (c *canvas) fill(r image.Rectangle, bg ink) {
	cell := uv.EmptyCell
	cell.Style.Bg = bg.Color
	c.FillArea(&cell, r.Intersect(c.Bounds()))
}

func (c *canvas) put(x, y, end int, text string, fg, bg ink, attrs uint8) int {
	return c.write(x, y, end, text, uv.Style{Fg: fg.Color, Bg: bg.Color, Attrs: attrs})
}

func (c *canvas) write(x, y, end int, text string, s uv.Style) int {
	if s.Fg == nil {
		s.Fg = c.Fg.Color
	}
	if s.Bg == nil {
		s.Bg = c.Bg.Color
	}
	if s.Fg != nil && s.Fg == s.Bg {
		s.Fg = c.Fg.Color
		if s.Fg == s.Bg {
			s.Fg = nil
		}
	}
	for t := clean(text); len(t) > 0 && x < min(c.width, end); {
		g, w := ansi.FirstGraphemeCluster(t, ansi.GraphemeWidth)
		if x+w > min(c.width, end) {
			break
		}
		if w > 0 {
			c.SetCell(x, y, &uv.Cell{Content: g, Width: w, Style: s})
		}
		x += w
		t = t[len(g):]
	}
	return x
}

func (c *canvas) caret(x, y int) {
	if image.Pt(x, y).In(c.Bounds()) {
		c.cursor = tea.NewCursor(x, y)
		c.cursor.Shape = tea.CursorBar
	}
}

func (c *canvas) input(x, y, end int, text string, bg ink, active bool) int {
	text = clean(text)
	if active && end > x {
		text = ansi.TruncateLeft(text, max(0, ansi.StringWidth(text)-(end-x-1)), "")
	}
	x = c.put(x, y, end, text, c.Fg, bg, 0)
	if active && x < end {
		c.caret(x, y)
	}
	return x
}

func ctrl(key string) event { return event{Kind: "key", Text: key, Ctrl: true} }
func (c *canvas) button(x, y, end int, label string, fg, bg ink, attrs uint8, action event) int {
	r := image.Rect(x, y, min(end, x+ansi.StringWidth(clean(label))), y+1)
	if x >= end {
		return x
	}
	c.zones = append(c.zones, zone{r, action})
	if c.hover.In(r) && c.state.Overlay == nil {
		fg, bg, attrs = c.Accent, c.Selection, uv.AttrBold
	}
	return c.put(x, y, end, label, fg, bg, attrs)
}

const (
	settingsIcon = "\uf013"
	paletteIcon  = "\uf120"
)

func (c *canvas) chrome() {
	s := &c.state
	w := c.width
	// With Pad, the top bar is a band of three rows with its content in the middle one.
	// The tab strip comes next. The path row and the editor have the background of the editor.
	top, row, tb := s.Pad, 1+2*s.Pad, c.BarBg
	if s.Pad > 0 && c.SideBg.Color != nil {
		tb = c.SideBg
	}
	c.fill(image.Rect(0, 0, w, row), tb)
	c.fill(image.Rect(0, row, w, row+1), c.BarBg)
	x := w - 2*s.Pad
	right := func(label string, fg ink, action event) {
		x -= ansi.StringWidth(clean(label))
		c.button(x, top, w-2*s.Pad, label, fg, tb, 0, action)
	}
	if w >= 14 {
		right(" ✕ ", c.Error, ctrl("q"))
	}
	if s.Icons && w >= 18 {
		right(" "+settingsIcon+" ", c.Fg, event{Kind: "settings"})
		right(" "+paletteIcon+" ", c.Accent, ctrl("k"))
	} else if w >= 34 {
		right(" Settings ", c.Fg, event{Kind: "settings"})
		right(" Commands ", c.Accent, ctrl("k"))
	}
	if w >= 60 {
		right(" Search ", c.Fg, ctrl("t"))
	}
	if s.Target != "" && w >= 40 {
		// One split button. The arrow runs the target. The name and the small arrow open the list of targets.
		label := " ▾ "
		if w >= 68 && x > ansi.StringWidth(clean(s.Target))+22 {
			label = " " + s.Target + " ▾ "
		}
		right(label, c.Fg, event{Kind: "key", Text: "f5", Shift: true})
		c.target = image.Rect(x, top, x+ansi.StringWidth(clean(label)), top+1)
		x--
		c.put(x, top, x+1, "│", c.Gutter, tb, 0)
		right(" ▶ ", c.GitAdded, event{Kind: "key", Text: "f5"})
	}
	margin := 2 * s.Pad
	c.button(margin, top, x, " ≡ ", c.Accent, tb, uv.AttrBold, ctrl("b"))
	project := clean(s.Project)
	if s.Icons && x > 12 {
		project = "\uf07c " + project
	}
	c.put(margin+4, top, x-1, ansi.Truncate(project, max(0, x-margin-5), "…"), c.Fg, tb, uv.AttrBold)
	a := s.Column
	x = a.X + s.Pad
	end := a.X + a.Width
	first := 0
	used := 0
	for i := s.Active; i >= 0 && i < len(s.Tabs); i-- {
		used += ansi.StringWidth(clean(s.Tabs[i])) + 1
		if i < s.Active && used > a.Width-3 {
			break
		}
		first = i
	}
	for i := first; i < len(s.Tabs) && x < end; i++ {
		fg, bg, attrs := c.Gutter, c.BarBg, uint8(0)
		if i == s.Active {
			fg, bg, attrs = c.TabActiveFg, c.pillBg(), uv.AttrBold
			if s.Pad > 0 {
				fg = c.Accent
			}
		}
		label := s.Tabs[i]
		if i == s.Active && ansi.StringWidth(label) > end-x && end-x > 6 {
			label = ansi.Truncate(clean(label), end-x-4, "…") + string([]rune(label)[len([]rune(label))-4:])
		}
		start := x
		next := min(end, x+ansi.StringWidth(clean(label)))
		whole := label == s.Tabs[i]
		var close image.Rectangle
		if next-x >= 5 {
			close = image.Rect(next-4, row, next, row+1)
			action := event{Kind: "closetab", Index: i}
			if i == s.Active {
				action = ctrl("w")
			}
			c.zones = append(c.zones, zone{close, action})
		}
		x = c.button(x, row, end, label, fg, bg, attrs, event{Kind: "tab", Index: i}) // one blank cell follows the tab
		if c.hover.In(image.Rect(start, row, next, row+1)) && s.Overlay == nil {
			bg = c.Selection
		}
		if i == s.Active && bg.Color != nil && next-start >= 5 {
			c.pillEnds(start, row, next, bg, c.BarBg)
		}
		if r := []rune(label); whole && len(r) >= 5 && next-start == len(r) {
			if s.Icons && i < len(s.TabIcons) && s.TabIcons[i].Color != nil {
				c.put(start+2, row, end, string(r[2]), s.TabIcons[i], bg, attrs)
			}
			mark, markFg := string(r[len(r)-3]), c.Gutter
			switch {
			case mark == "●":
				markFg = c.Warning
			case i == s.Active:
				markFg = c.Accent
			}
			if c.hover.In(close) && c.state.Overlay == nil {
				markFg = c.Error
			}
			if close != (image.Rectangle{}) {
				c.put(next-3, row, end, mark, markFg, bg, attrs)
			}
		}
		x++
	}
	if end-x >= 3 {
		c.button(x, row, end, " + ", c.Accent, c.BarBg, 0, ctrl("n"))
	}
	if c.height >= 9 {
		y, limit, pathBg := row+1, end, c.BarBg
		if s.Pad > 0 {
			pathBg = c.Bg
		}
		c.fill(image.Rect(a.X, y, end, y+1), pathBg)
		if s.Markdown && end-a.X >= 30 {
			// The active side has the color of the active tab. Click the other side to switch.
			limit = end - 14
			if c.model.embed != nil {
				c.button(limit+1, y, end, " Write ", c.Gutter, pathBg, 0, event{Kind: "write"})
				c.put(limit+8, y, end, " Read ", c.TabActiveFg, c.TabActiveBg, uv.AttrBold)
			} else {
				c.put(limit+1, y, end, " Write ", c.TabActiveFg, c.TabActiveBg, uv.AttrBold)
				c.button(limit+8, y, end, " Read ", c.Gutter, pathBg, 0, event{Kind: "read"})
			}
		}
		// The path starts where the text starts.
		indent := 1 + s.Pad
		if len(s.Panes) > 0 && len(s.Panes[0].Lines) > 0 {
			indent = max(indent, ansi.StringWidth(s.Panes[0].Lines[0].Mark+s.Panes[0].Lines[0].Number))
		}
		c.button(a.X, y, limit, strings.Repeat(" ", indent)+s.Path, c.Gutter, pathBg, 0, ctrl("p"))
	}
	b := s.Side
	if b.Width < 4 {
		return
	}
	br := b.X + b.Width
	c.fill(image.Rect(b.X, row, br, c.height-1), c.SideBg)
	edge := br
	if b.X > 0 {
		edge = b.X - 1
	}
	for y := row; y < c.height-1 && !c.layered() && !s.Frame; y++ {
		c.put(edge, y, edge+1, "│", c.Gutter, c.SideBg, 0)
	}
	// With Pad the header is a chip of its own. It has the colour of the bars, with one cell of margin at each end.
	head, plusEnd, x0, lead := c.SideBg, br, b.X, strings.Repeat(" ", 1+s.Pad)
	if s.Pad > 0 && c.BarBg.Color != nil {
		head, plusEnd, x0, lead = c.BarBg, br-1, b.X+1, strings.Repeat(" ", s.Pad)
		c.fill(image.Rect(x0, row, br-1, row+1), head)
		if s.Icons {
			c.pillEnds(b.X, row, br, head, c.SideBg)
		}
	}
	title, switchFg := s.Project, c.Gutter
	if s.SideTitle != "" {
		title, switchFg = s.SideTitle, c.Accent
	}
	name := ansi.Truncate(clean(title), max(0, br-6-x0-len(lead)), "…")
	c.button(x0, row, br-6, lead+name, c.Accent, head, uv.AttrBold, ctrl("e"))
	c.button(br-6, row, br-3, " ± ", switchFg, head, 0, event{Kind: "key", Alt: true, Text: "g"})
	c.button(br-3, row, plusEnd, " + ", c.Gutter, head, 0, event{Kind: "key", Alt: true, Text: "n"})
	for i, f := range s.Files {
		y := b.Y + i
		bg, attrs := c.SideBg, uint8(0)
		if f.Selected {
			attrs = uv.AttrBold
		}
		if f.Selected && s.SidebarFocus || c.hover.Y == y && c.hover.In(b.bounds()) {
			bg = c.Selection
			c.fill(image.Rect(b.X, y, br, y+1), bg)
		}
		for k := 0; k < f.Depth; k++ {
			c.put(b.X+1+2*k, y, br, "│", c.Gutter, bg, 0)
		}
		c.put(b.X+2*f.Depth, y, br, f.Text, f.Fg, bg, attrs)
		if r := []rune(f.Text); f.IconFg.Color != nil && len(r) > 1 {
			c.put(b.X+2*f.Depth+1, y, br, string(r[1]), f.IconFg, bg, attrs)
		}
	}
}

func (c *canvas) editor(p pane, i int) {
	a := p.Area
	end := a.X + a.Width - 1
	if i > 0 {
		for y := a.Y; y < a.Y+a.Height; y++ {
			c.put(a.X-1, y, a.X, "│", c.Gutter, c.Bg, 0)
		}
	}
	for j, line := range p.Lines {
		y := a.Y + j
		bg, attrs := c.Bg, uint8(0)
		if line.Current {
			attrs = uv.AttrBold
			if c.theme.Line.Color != nil {
				bg = c.theme.Line
				c.fill(image.Rect(a.X, y, end, y+1), bg)
			}
		}
		x := c.put(a.X, y, end, line.Mark, line.Color, bg, 0)
		x = c.put(x, y, end, line.Number, line.Fg, bg, attrs)
		for _, span := range line.Spans {
			t := span.Style
			st := uv.Style{Fg: t.Fg.Color, Bg: bg.Color}
			if t.Selected {
				st.Bg = c.Selection.Color
			}
			if t.Bold {
				st.Attrs |= uv.AttrBold
			}
			if t.Dim {
				st.Attrs |= uv.AttrFaint
			}
			if t.Reverse {
				st.Attrs |= uv.AttrReverse
			}
			if t.Underline.Color != nil {
				st.Underline = uv.UnderlineSingle
				st.UnderlineColor = t.Underline.Color
			}
			x = c.write(x, y, end, span.Text, st)
		}
	}
	if p.Thumb != nil && a.Width > 0 {
		for j := 0; j < p.Thumb[1]; j++ {
			c.put(end, a.Y+p.Thumb[0]+j, end+1, "┃", c.Gutter, c.Bg, 0)
		}
	}
	if p.Cursor != nil {
		c.caret(p.Cursor[0], p.Cursor[1])
	}
}

func (c *canvas) welcome() {
	if c.height < 15 || len(c.state.Panes) != 1 {
		return
	}
	a := c.state.Panes[0].Area
	if a.Width < 32 {
		return
	}
	x, y := a.X+(a.Width-32)/2, a.Y+(a.Height-9)/3
	c.fill(a.bounds(), c.Bg)
	c.cursor = nil
	c.put(x, y, x+32, c.state.Project, c.Accent, c.Bg, uv.AttrBold)
	actions := []struct {
		label, key string
		e          event
	}{
		{"Open a file", "Ctrl+P", ctrl("p")}, {"Search in the project", "Ctrl+T", ctrl("t")},
		{"New file", "Alt+N", event{Kind: "key", Text: "n", Alt: true}}, {"Command palette", "Ctrl+K", ctrl("k")},
		{"Run", "F5", event{Kind: "key", Text: "f5"}}, {"Choose the run target", "Shift+F5", event{Kind: "key", Text: "f5", Shift: true}}, {"Quit", "Ctrl+Q", ctrl("q")},
	}
	for i, a := range actions {
		c.button(x, y+2+i, x+32, fmt.Sprintf("%-24s%s", a.label, a.key), c.Fg, c.Bg, 0, a.e)
	}
}

func (c *canvas) status() {
	s := &c.state
	w, y := c.width, c.height-1
	bg := c.StatusBg
	c.fill(image.Rect(0, y, w, y+1), bg)
	pos := fmt.Sprintf(" Ln %d, Col %d ", s.Line, s.Col)
	if w >= 60 {
		pos += " " + s.Lang + " "
	}
	if s.Lsp != "" && w >= 72 {
		pos += s.Lsp + " "
	}
	if s.Note != "" && ansi.StringWidth(clean(s.Note))+len(pos)+2 > w {
		pos = ""
	}
	end := max(0, w-ansi.StringWidth(clean(pos)))
	c.button(end, y, w, pos, c.StatusFg, bg, 0, ctrl("g"))
	if s.Note != "" {
		c.put(1, y, end, s.Note, c.StatusFg, bg, uv.AttrBold)
		return
	}
	if s.Saving {
		c.put(1, y, end, "Saving…", c.Accent, bg, 0)
		return
	}
	x := 0
	if s.Branch != "" {
		branch := " " + s.Branch
		if s.Icons {
			branch = " \ue0a0 " + s.Branch
		}
		if s.Dirty {
			branch += " *"
		}
		x = c.put(0, y, end, ansi.Truncate(clean(branch), max(0, end/2), "…"), c.Accent, bg, 0)
	}
	if s.Errors+s.Warnings > 0 {
		label := fmt.Sprintf(" %d error", s.Errors)
		if s.Errors != 1 {
			label += "s"
		}
		label += fmt.Sprintf(" · %d warning", s.Warnings)
		if s.Warnings != 1 {
			label += "s"
		}
		fg := c.Warning
		if s.Errors > 0 {
			fg = c.Error
		}
		x = c.button(x, y, end, label, fg, bg, 0, event{Kind: "key", Text: "f8"})
	}
	for _, h := range [][2]string{{" Ctrl+K commands ", "k"}, {" Ctrl+P files ", "p"}, {" Ctrl+F find ", "f"}} {
		if end-x < len(h[0]) {
			break
		}
		x = c.button(x, y, end, h[0], c.StatusFg, bg, 0, ctrl(h[1]))
	}
}

func (c *canvas) start(m *menu) {
	a := m.Area
	x, y, end := a.X, a.Y, a.X+a.Width
	c.put(x+2, y, end, m.Greeting, c.Accent, c.Bg, uv.AttrBold)
	c.put(x+2, y+1, end, m.Detail, c.Gutter, c.Bg, 0)
	y += 3
	c.fill(image.Rect(x, y, end, y+1), c.BarBg)
	c.put(x, y, end, "▏ ", c.Accent, c.BarBg, uv.AttrBold)
	if m.Query == "" {
		c.put(x+2, y, end, "Search, or type a path or a new file name", c.Gutter, c.BarBg, 0)
	}
	c.input(x+2, y, end, m.Query, c.BarBg, true)
	for i, r := range m.Rows {
		row := y + 2 + i
		if r.Title != "" {
			c.put(x+2, row, end, r.Title, c.Gutter, c.Bg, uv.AttrBold)
			continue
		}
		fg, bg, attrs := c.Fg, c.Bg, uint8(0)
		if r.Folder {
			fg = c.Dir
		}
		if r.Index == m.Selected {
			fg, bg, attrs = c.Accent, c.Selection, uv.AttrBold
			c.fill(image.Rect(x, row, end, row+1), bg)
			c.put(x, row, end, "›", fg, bg, attrs)
		}
		next := c.put(x+2, row, end-1, r.Label, fg, bg, attrs)
		c.put(next+2, row, end-1, r.Detail, c.Gutter, bg, 0)
		c.put(end-1, row, end, r.Mark, r.Color, bg, 0)
		c.zones = append(c.zones, zone{image.Rect(x, row, end, row+1), event{Kind: "choose", Index: r.Index}})
	}
	hint := "↑↓ Move   → Into   ← Back   Enter Open   Esc Editor   Ctrl+K Commands   Ctrl+Q Quit"
	if c.width < ansi.StringWidth(hint) {
		hint = "↑↓ Move   Enter Open   Esc Editor"
	}
	c.put(max(0, (c.width-ansi.StringWidth(hint))/2), c.height-1, c.width, hint, c.Gutter, c.Bg, 0)
}

func (c *canvas) dialog(d *dialog) {
	cursor := c.cursor
	c.cursor = nil
	if d.Kind == "source" {
		c.source(d)
		return
	}
	if d.Kind == "bar" {
		a := c.state.Column
		y := c.height - 2
		if d.Replace {
			y--
		}
		end := a.X + a.Width
		c.fill(image.Rect(a.X, y, end, c.height-1), c.BarBg)
		x := c.put(a.X, y, end, " "+d.Title+"  ", c.Accent, c.BarBg, uv.AttrBold)
		x = c.input(x, y, end, d.Query, c.BarBg, d.Field == 0)
		fg := c.Gutter
		if d.Bad {
			fg = c.Error
		}
		c.put(x+3, y, end, d.Hint, fg, c.BarBg, 0)
		if d.Replace {
			x = c.put(a.X, y+1, end, " With  ", c.Accent, c.BarBg, uv.AttrBold)
			c.input(x, y+1, end, d.With, c.BarBg, d.Field == 1)
		}
		return
	}
	w := min(84, max(1, c.width-4))
	h := max(1, len(d.Rows)) + 5
	y := 1
	switch d.Kind {
	case "settings":
		w = min(w, 68)
		h += 2
		y = max(0, (c.height-h)/2)
	case "prompt":
		w = min(56, max(1, c.width-4))
		h = 6
		y = max(0, (c.height-h)/3)
	case "menu":
		w = 8
		for _, r := range d.Rows {
			n := ansi.StringWidth(clean(r[0])) + 5
			if r[1] != "" {
				n += ansi.StringWidth(clean(r[1])) + 2
			}
			w = max(w, n)
		}
		w = min(w, c.width)
		h = len(d.Rows) + 2
	case "info":
		h = len(d.Lines) + 2
		y = max(0, (c.height-h)/3)
	case "complete":
		w = min(w, 56)
		h = len(d.Rows) + 2
		c.cursor = cursor
	}
	h = min(c.height, h)
	x := (c.width - w) / 2
	if d.Kind == "complete" && cursor != nil {
		below, above := c.height-cursor.Y-1, cursor.Y
		if h <= below || below >= above {
			y = cursor.Y + 1
			h = min(h, max(0, below))
		} else {
			h = min(h, above)
			y = cursor.Y - h
		}
		x = max(0, min(cursor.X, c.width-w))
	}
	if d.Kind == "menu" {
		x, y = d.X, d.Y
		if x < 0 && c.target.Empty() {
			x, y = c.width-w, 1
		} else if x < 0 {
			x, y = c.target.Min.X, c.target.Max.Y
		}
		x = max(0, min(x, c.width-w))
	}
	y = min(y, c.height-h)
	end := x + w
	c.popup = image.Rect(x, y, end, y+h)
	c.images = slices.DeleteFunc(c.images, func(im tea.Image) bool {
		return image.Pt(im.X, im.Y).In(c.popup)
	})
	bg := c.PopupBg
	c.fill(c.popup, bg)
	if w < 4 || h < 2 {
		return
	}
	rule := strings.Repeat("─", w-2)
	c.put(x, y, end, "╭"+rule+"╮", c.Gutter, bg, 0)
	c.put(x, y+h-1, end, "╰"+rule+"╯", c.Gutter, bg, 0)
	for i := 1; i < h-1; i++ {
		c.put(x, y+i, end, "│", c.Gutter, bg, 0)
		c.put(end-1, y+i, end, "│", c.Gutter, bg, 0)
	}
	if d.Title != "" {
		title := d.Title
		if c.state.Icons {
			switch title {
			case "Settings":
				title = settingsIcon + " " + title
			case "Command palette":
				title = paletteIcon + " " + title
			}
		}
		limit := end - 1
		if (d.Kind == "settings" || d.Kind == "picker") && w >= 12 {
			limit = end - 5
			c.button(limit, y, end-1, " ✕ ", c.Gutter, bg, 0, event{Kind: "key", Text: "esc"})
		}
		c.put(x+2, y, limit, " "+title+" ", c.Accent, bg, uv.AttrBold)
	}
	row := y + 1
	if d.Kind == "prompt" {
		c.fill(image.Rect(x+2, y+2, end-2, y+3), c.BarBg)
		c.put(x+2, y+2, end-2, " ›", c.Accent, c.BarBg, uv.AttrBold)
		c.input(x+5, y+2, end-3, d.Query, c.BarBg, true)
		c.put(x+3, y+4, end-2, d.Hint, c.Gutter, bg, 0)
		return
	}
	if d.Kind == "info" {
		for _, line := range d.Lines {
			if row >= y+h-1 {
				break
			}
			c.put(x+2, row, end-1, line, c.Fg, bg, 0)
			row++
		}
		return
	}
	if d.Kind == "settings" && h >= 6 {
		sub, hint := d.Sub, d.Hint
		if sub == "" {
			sub = "This session"
		}
		if hint == "" {
			hint = "↑↓ Move   Enter Change   Esc Close"
		}
		c.put(x+3, row, end-1, sub, c.Gutter, bg, 0)
		c.put(x, row+1, end, "├"+rule+"┤", c.Gutter, bg, 0)
		row += 3
		c.put(x+3, y+h-2, end-1, hint, c.Gutter, bg, 0)
	}
	if d.Kind == "picker" {
		c.put(x+2, row, end-1, "›", c.Accent, bg, uv.AttrBold)
		c.input(x+4, row, end-2, d.Query, bg, true)
		c.put(x, row+1, end, "├"+rule+"┤", c.Gutter, bg, 0)
		row += 2
		hint := d.Hint
		if hint == "" {
			hint = fmt.Sprintf("%d results", d.Count)
		}
		if d.Busy {
			spinner := []string{"⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"}
			if d.Hint == "" {
				hint = "Loading files…"
			}
			hint = spinner[time.Now().UnixMilli()/80%10] + " " + hint
		}
		if len(d.Rows) == 0 && !d.Busy {
			c.put(x+2, row, end-2, "No match", c.Gutter, bg, 0)
		}
		if h >= 6 {
			c.put(x+2, y+h-2, end-1, hint+"    ↑↓ Move   Enter Open   Esc Close", c.Gutter, bg, 0)
		}
	}
	for i, r := range d.Rows {
		if row >= y+h-1 {
			break
		}
		at := i + d.Offset
		fg, detail, fill, attrs := c.Fg, c.Gutter, bg, uint8(0)
		if at == d.Selected {
			fg, detail, fill, attrs = c.TabActiveFg, c.TabActiveFg, c.TabActiveBg, uv.AttrBold
			if fill.Color == nil || fill.Color == bg.Color {
				fill = c.Selection
			}
			c.fill(image.Rect(x+1, row, end-1, row+1), fill)
			c.put(x+1, row, end-1, "›", fg, fill, attrs)
		}
		right := clean(r[1])
		if ansi.StringWidth(right) > w/2 {
			right = ""
		}
		rx := end - 2 - ansi.StringWidth(right)
		c.put(x+3, row, rx-1, ansi.Truncate(clean(r[0]), max(0, rx-x-4), "…"), fg, fill, attrs)
		c.put(rx, row, end-1, right, detail, fill, 0)
		c.zones = append(c.zones, zone{image.Rect(x+1, row, end-1, row+1), event{Kind: "choose", Index: at}})
		row++
	}
}

// source draws the commit view over the whole window: the changed files, the diff or the graph, and the message box.
func (c *canvas) source(d *dialog) {
	w, h := c.width, c.height
	c.popup = c.Bounds()
	c.fill(c.Bounds(), c.Bg)
	c.fill(image.Rect(0, 0, w, 1), c.BarBg)
	x := c.put(0, 0, w, " "+clean(d.Title)+"   ", c.Accent, c.BarBg, uv.AttrBold)
	for i, name := range []string{" Changes ", " Graph "} {
		fg, bg, attrs := c.Gutter, c.BarBg, uint8(0)
		if (i == 1) == d.ShowGraph {
			fg, bg, attrs = c.TabActiveFg, c.pillBg(), uv.AttrBold
		}
		x = c.button(x, 0, w, name, fg, bg, attrs, event{Kind: "source", Text: "view", Index: i}) + 1
	}
	c.put(max(x, w-12), 0, w, " Esc closes ", c.Gutter, c.BarBg, 0)

	rows := max(1, d.RowsCount)
	lw := min(max(w*2/5, 28), max(10, w-20))
	if d.ShowGraph {
		lw = 0
	} else {
		for y := 1; y <= rows; y++ {
			c.put(lw, y, lw+1, "│", c.Gutter, c.Bg, 0)
		}
	}
	for i, r := range d.List {
		y := 1 + i
		if d.ShowGraph || y > rows {
			break
		}
		if r.Kind == "head" {
			c.put(1, y, lw, r.Text, c.Accent, c.Bg, uv.AttrBold)
			continue
		}
		bg, attrs := c.Bg, uint8(0)
		if r.Selected {
			bg, attrs = c.Selection, uv.AttrBold
			c.fill(image.Rect(0, y, lw, y+1), bg)
		}
		c.zones = append(c.zones, zone{image.Rect(0, y, 5, y+1), event{Kind: "source", Text: "toggle", Index: r.Index}})
		c.zones = append(c.zones, zone{image.Rect(0, y, lw, y+1), event{Kind: "source", Text: "row", Index: r.Index}})
		mark, fg := "○", c.Gutter
		if r.Staged {
			mark, fg = "●", c.GitAdded
		}
		c.put(1, y, lw, mark, fg, bg, 0)
		switch r.Status {
		case "A", "U":
			fg = c.GitAdded
		case "D":
			fg = c.Error
		default:
			fg = c.Warning
		}
		c.put(3, y, lw, r.Status, fg, bg, uv.AttrBold)
		c.put(5, y, lw, clean(r.Text), c.Fg, bg, attrs)
	}
	if len(d.List) == 0 && !d.ShowGraph {
		c.put(1, 1, lw, "No changes", c.Gutter, c.Bg, 0)
	}

	if d.ShowGraph {
		for i, g := range d.Graph {
			y := 1 + i
			if y > rows {
				break
			}
			x := c.put(1, y, w, g.Graph, c.Warning, c.Bg, 0)
			if g.Hash == "" {
				continue
			}
			x = c.put(x, y, w, g.Hash+" ", c.Accent, c.Bg, 0)
			if g.Refs != "" {
				x = c.put(x, y, w, "("+clean(g.Refs)+") ", c.Warning, c.Bg, uv.AttrBold)
			}
			right := clean(g.Author + " · " + g.When)
			c.put(max(x, w-1-ansi.StringWidth(right)), y, w, right, c.Gutter, c.Bg, 0)
			c.put(x, y, w-2-ansi.StringWidth(right), clean(g.Subject), c.Fg, c.Bg, 0)
		}
		if len(d.Graph) == 0 {
			c.put(1, 1, w, "No commits", c.Gutter, c.Bg, 0)
		}
	} else {
		dx := lw + 2
		c.put(dx, 1, w, clean(d.DiffTitle), c.Accent, c.Bg, uv.AttrBold)
		for i, line := range d.Diff {
			y := 2 + i
			if y > rows {
				break
			}
			fg := c.Fg
			switch {
			case strings.HasPrefix(line, "+++"), strings.HasPrefix(line, "---"), strings.HasPrefix(line, "diff "), strings.HasPrefix(line, "index "):
				fg = c.Gutter
			case strings.HasPrefix(line, "+"):
				fg = c.GitAdded
			case strings.HasPrefix(line, "-"):
				fg = c.Error
			case strings.HasPrefix(line, "@@"):
				fg = c.Accent
			}
			c.put(dx, y, w, strings.ReplaceAll(clean(line), "\t", "    "), fg, c.Bg, 0)
		}
	}

	my := h - 3
	c.fill(image.Rect(0, my, w, my+1), c.BarBg)
	x = c.put(0, my, w, " Message  ", c.Accent, c.BarBg, uv.AttrBold)
	button := " Commit "
	bx := w - ansi.StringWidth(button) - 1
	c.zones = append(c.zones, zone{image.Rect(x, my, bx-1, my+1), event{Kind: "source", Text: "message"}})
	c.input(x, my, bx-1, d.Query, c.BarBg, d.Field == 1)
	c.button(bx, my, w, button, c.TabActiveFg, c.pillBg(), uv.AttrBold, event{Kind: "source", Text: "commit"})
	fg := c.Gutter
	if d.Bad {
		fg = c.Error
	}
	c.put(1, h-2, w, clean(d.Hint), fg, c.Bg, 0)
	c.put(1, h-1, w, "Space stage · a stage all · u unstage all · c message · g graph · PgUp PgDn scroll", c.Gutter, c.Bg, 0)
}
