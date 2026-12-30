# Select a word, add the next matches with Ctrl+D, and type once at every cursor.
Output multicursor.gif
Source common.tape

Type "cd tideline && zein src/tides.rs" Enter
Sleep 2s
Ctrl+G
Type "6" Enter
Sleep 600ms
Right 12
Ctrl+D
Sleep 500ms
Ctrl+D
Sleep 500ms
Ctrl+D
Sleep 500ms
Ctrl+D
Sleep 1s
Screenshot multicursor.png
Type "Component"
Sleep 1s
Screenshot multicursor-typed.png
Sleep 1s
