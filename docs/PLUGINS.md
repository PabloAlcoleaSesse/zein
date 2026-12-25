# Plugins

A plugin is a Lua 5.4 file. Put it in `~/.config/zen/plugins/` (or `$XDG_CONFIG_HOME/zen/plugins/`). The editor loads every `.lua` file there at start, in the order of the names. A plugin that fails to load gives a message in the status bar. The other plugins still load.

A plugin is trusted code. It can use `io` and `os`. Install only plugins that you trust.

## API

| Call | What it does |
| --- | --- |
| `zen.command(name, fn)` | Add a command to the palette (`Ctrl+K`). |
| `zen.on(event, fn)` | Run `fn` on an event. The events are `"open"` and `"save"`. `fn` gets the file path. |
| `zen.notify(text)` | Show a message in the status bar. |
| `zen.buffer.text()` | The whole text of the active file. |
| `zen.buffer.selection()` | The selected text, or `nil`. |
| `zen.buffer.path()` | The path of the file, or `nil`. |
| `zen.buffer.cursor()` | The line and the column of the cursor. Both start at 1. |
| `zen.buffer.insert(text)` | Replace the selection with `text`, or insert it at the cursor. One undo step. |
| `zen.version` | The version of the editor. |

A plugin does not change the text itself. `zen.buffer.insert` and `zen.notify` queue actions. The editor does them after the function ends. The `"open"` hook also runs for files that open at startup, after the first frame.

## Example

```lua
-- ~/.config/zen/plugins/shout.lua
zen.command("Make the selection upper case", function()
  local s = zen.buffer.selection()
  if s then zen.buffer.insert(s:upper()) end
end)

zen.on("save", function(path)
  zen.notify("Saved " .. path)
end)
```

Press `Ctrl+K`, type "upper" and press Enter.
