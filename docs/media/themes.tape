# The fixed themes: zein-dark, then zein-light, then mono. (The terminal theme takes the colours of
# your own terminal, so see the Ghostty pictures for it.)
Output themes.gif
Source common.tape

Type "cd tideline && zein src/tides.rs" Enter
Sleep 2s
Ctrl+G
Type "12" Enter
Sleep 1s
Screenshot theme-zein-dark.png
Ctrl+K
Type "switch theme" Sleep 700ms
Enter
Sleep 1500ms
Screenshot theme-zein-light.png
Ctrl+K
Type "switch theme" Sleep 700ms
Enter
Sleep 1500ms
Screenshot theme-mono.png
Sleep 500ms
