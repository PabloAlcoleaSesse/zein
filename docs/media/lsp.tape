# The language server: format, rename, references and symbols (gopls).
Output lsp.gif
Source common.tape

Type "cd ledger && zein ledger.go" Enter
Sleep 4s
Ctrl+G
Type "32" Enter
Sleep 1s
Screenshot before-format.png
Ctrl+K
Type "format" Sleep 700ms
Enter
Sleep 2s
Screenshot format.png
Ctrl+G
Type "13" Enter
Right 7
Ctrl+K
Type "rename" Sleep 700ms
Enter
Sleep 1s
Backspace 5
Type "sumAll" Sleep 600ms
Screenshot rename.png
Enter
Sleep 2s
Ctrl+K
Type "references" Sleep 700ms
Enter
Sleep 2s
Screenshot references.png
Escape
Ctrl+K
Type "go to a symbol" Sleep 700ms
Enter
Sleep 1500ms
Screenshot symbols.png
Sleep 500ms
