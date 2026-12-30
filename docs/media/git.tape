# Git: marks in the gutter, blame in the status bar, the changes view, the commit graph.
Output git.gif
Source common.tape

Type "cd tideline && zein src/main.rs" Enter
Sleep 2s
Ctrl+K
Type "blame" Sleep 700ms
Enter
Sleep 2500ms
Screenshot blame.png
Alt+G
Sleep 1500ms
Screenshot changes.png
Ctrl+K
Type "graph" Sleep 700ms
Enter
Sleep 2s
Screenshot graph.png
Sleep 500ms
