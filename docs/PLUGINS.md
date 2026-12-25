# Plugins

A plugin is a Lua 5.4 file. Put it in `~/.config/zein/plugins/` (or `$XDG_CONFIG_HOME/zein/plugins/`). The editor loads every `.lua` file there at start, in the order of the names. A plugin that fails to load gives a message in the status bar. The other plugins still load.

A plugin is trusted code. It can use `io` and `os`. Install only plugins that you trust.

## API

| Call | What it does |
| --- | --- |
| `zein.command(name, fn)` | Add a command to the palette (`Ctrl+K`). |
| `zein.on(event, fn)` | Run `fn` on an event. The events are `"open"` and `"save"`. `fn` gets the file path. |
| `zein.notify(text)` | Show a message in the status bar. |
| `zein.buffer.text()` | The whole text of the active file. |
| `zein.buffer.selection()` | The selected text, or `nil`. |
| `zein.buffer.path()` | The path of the file, or `nil`. |
| `zein.buffer.cursor()` | The line and the column of the cursor. Both start at 1. |
| `zein.buffer.insert(text)` | Replace the selection with `text`, or insert it at the cursor. One undo step. |
| `zein.version` | The version of the editor. |

A plugin does not change the text itself. `zein.buffer.insert` and `zein.notify` queue actions. The editor does them after the function ends. The `"open"` hook also runs for files that open at startup, after the first frame.

## Example

```lua
-- ~/.config/zein/plugins/shout.lua
zein.command("Make the selection upper case", function()
  local s = zein.buffer.selection()
  if s then zein.buffer.insert(s:upper()) end
end)

zein.on("save", function(path)
  zein.notify("Saved " .. path)
end)
```

Press `Ctrl+K`, type "upper" and press Enter.
