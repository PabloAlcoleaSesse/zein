package main

import (
	tea "charm.land/bubbletea/v2"
	"os/exec"
	"strings"
	"testing"
	"time"
)

func TestEmbeddedProgramDrawsInItsArea(t *testing.T) {
	msgs := make(chan tea.Msg, 64)
	e, err := startEmbedded(func(m tea.Msg) { msgs <- m }, exec.Command("sh", "-c", "printf 'hello leaf'"), rect{Width: 20, Height: 3}, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer e.close()
	timeout := time.After(5 * time.Second)
	for {
		select {
		case m := <-msgs:
			if _, ok := m.(embedEnd); ok {
				var row strings.Builder
				for x := 0; x < 20; x++ {
					row.WriteString(e.term.CellAt(x, 0).Content)
				}
				if got := strings.TrimSpace(row.String()); got != "hello leaf" {
					t.Fatalf("row 0 is %q", got)
				}
				return
			}
		case <-timeout:
			t.Fatal("the program did not end")
		}
	}
}

// leaf asks `CSI 5 n` and waits 2 seconds for `CSI 0 n`. The emulator answers `CSI ? 0 n`, so the program must get the plain form.
func TestEmbeddedProgramGetsTheStandardStatusAnswer(t *testing.T) {
	out := make(chan string, 1)
	e, err := startEmbedded(func(tea.Msg) {}, exec.Command("sh", "-c", `printf '\033[5n\033[c'; stty raw -echo; dd bs=1 count=12 2>/dev/null > "$0"; cat "$0"`, t.TempDir()+"/answer"), rect{Width: 20, Height: 3}, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer e.close()
	go func() {
		var buf strings.Builder
		for i := 0; i < 50 && buf.Len() < 12; i++ {
			time.Sleep(50 * time.Millisecond)
			buf.Reset()
			for y := 0; y < 3; y++ {
				for x := 0; x < 20; x++ {
					buf.WriteString(e.term.CellAt(x, y).Content)
				}
			}
			if strings.Contains(buf.String(), "[0n") || strings.Contains(buf.String(), "[?0n") {
				break
			}
		}
		out <- buf.String()
	}()
	got := <-out
	if strings.Contains(got, "[?0n") || !strings.Contains(got, "[0n") {
		t.Fatalf("the program got %q", got)
	}
}
