//! A small client for language servers (LSP).
//!
//! It starts the server, keeps its documents in sync and asks for diagnostics, completions,
//! hover text and definitions. Column numbers that come from the server count UTF-16 units.
//! Use `utf16_col` and `char_col` to convert them.

use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, Sender, TryRecvError, channel},
    thread,
};

// ----- messages on the wire -----

/// A message with its `Content-Length` header.
pub fn frame(msg: &Value) -> Vec<u8> {
    let body = msg.to_string();
    let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    out.extend(body.as_bytes());
    out
}

/// Read one message. `None` means the stream has ended.
pub fn read_frame(r: &mut impl BufRead) -> io::Result<Option<Value>> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_string());
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = Some(
                v.trim()
                    .parse::<usize>()
                    .map_err(|_| bad("bad Content-Length"))?,
            );
        }
    }
    let mut body = vec![0; len.ok_or_else(|| bad("no Content-Length"))?];
    r.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|e| bad(&e.to_string()))
}

// ----- paths and columns -----

pub fn path_to_uri(p: &Path) -> String {
    let mut out = String::from("file://");
    for b in p.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::with_capacity(rest.len());
    let mut i = 0;
    while i < rest.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            rest[i],
            rest.get(i + 1).and_then(|&b| hex(b)),
            rest.get(i + 2).and_then(|&b| hex(b)),
        ) {
            (b'%', Some(h), Some(l)) => {
                out.push((h * 16 + l) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok().map(PathBuf::from)
}

/// The UTF-16 column of a char column.
pub fn utf16_col(line: &str, char_col: usize) -> usize {
    line.chars().take(char_col).map(char::len_utf16).sum()
}

/// The char column of a UTF-16 column. A column inside a pair rounds down.
pub fn char_col(line: &str, utf16: usize) -> usize {
    let mut acc = 0;
    for (i, c) in line.chars().enumerate() {
        if acc + c.len_utf16() > utf16 {
            return i;
        }
        acc += c.len_utf16();
    }
    line.chars().count()
}

// ----- what the server tells us -----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Error,
    Warning,
    Info,
    Hint,
}

#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
    pub severity: Severity,
    pub message: String,
    /// The `code` and the `source` that the server sent. A server wants them back in a code action request.
    pub code: Option<Value>,
    pub source: Option<String>,
}

impl Diagnostic {
    /// The diagnostic as the server sent it. A code action request carries it.
    pub fn to_json(&self) -> Value {
        let severity = match self.severity {
            Severity::Error => 1,
            Severity::Warning => 2,
            Severity::Info => 3,
            Severity::Hint => 4,
        };
        let mut v = json!({
            "range": {"start": {"line": self.line, "character": self.col}, "end": {"line": self.end_line, "character": self.end_col}},
            "severity": severity, "message": self.message,
        });
        if let Some(code) = &self.code {
            v["code"] = code.clone();
        }
        if let Some(source) = &self.source {
            v["source"] = json!(source);
        }
        v
    }
}

/// A change of text. The columns count UTF-16 units, as in the protocol.
#[derive(Clone, Debug, PartialEq)]
pub struct TextEdit {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub text: String,
}

/// The changes of one file.
#[derive(Clone, Debug)]
pub struct FileEdit {
    pub path: PathBuf,
    pub edits: Vec<TextEdit>,
}

/// A fix or a refactoring that the server offers, with the edits that it makes.
#[derive(Clone, Debug)]
pub struct CodeAction {
    pub title: String,
    pub edit: Vec<FileEdit>,
    pub preferred: bool,
}

/// A name in a file: a function, a class, and so on. `depth` is the nesting.
#[derive(Clone, Debug)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    pub depth: usize,
    pub line: usize,
    pub col: usize,
}

/// What the server can do, from its answer to `initialize`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Caps {
    pub format: bool,
    pub rename: bool,
    pub references: bool,
    pub actions: bool,
    pub symbols: bool,
}

pub fn parse_text_edits(result: &Value) -> Vec<TextEdit> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            Some(TextEdit {
                start: pos(&e["range"]["start"])?,
                end: pos(&e["range"]["end"])?,
                text: e["newText"].as_str()?.to_string(),
            })
        })
        .collect()
}

/// The text edits of a `WorkspaceEdit`. A file operation (create, rename, delete) is left out.
pub fn parse_workspace_edit(result: &Value) -> Vec<FileEdit> {
    let mut files = vec![];
    if let Some(map) = result["changes"].as_object() {
        for (uri, edits) in map {
            if let Some(path) = uri_to_path(uri) {
                files.push(FileEdit {
                    path,
                    edits: parse_text_edits(edits),
                });
            }
        }
    }
    for change in result["documentChanges"].as_array().into_iter().flatten() {
        if let Some(path) = change["textDocument"]["uri"].as_str().and_then(uri_to_path) {
            files.push(FileEdit {
                path,
                edits: parse_text_edits(&change["edits"]),
            });
        }
    }
    files.retain(|f| !f.edits.is_empty());
    files
}

/// The code actions that carry an edit. An action that only runs a server command is left out.
pub fn parse_code_actions(result: &Value) -> Vec<CodeAction> {
    result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let edit = parse_workspace_edit(&a["edit"]);
            (!edit.is_empty()).then(|| CodeAction {
                title: a["title"].as_str().unwrap_or("Fix").to_string(),
                edit,
                preferred: a["isPreferred"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn symbol_kind(n: u64) -> &'static str {
    match n {
        2 => "module",
        3 => "namespace",
        5 => "class",
        6 => "method",
        7 => "property",
        8 => "field",
        9 => "constructor",
        10 => "enum",
        11 => "interface",
        12 => "function",
        13 => "variable",
        14 => "constant",
        22 => "member",
        23 => "struct",
        26 => "type",
        _ => "symbol",
    }
}

/// The symbols of a file as a flat list. A tree (`DocumentSymbol`) keeps its depth.
pub fn parse_symbols(result: &Value) -> Vec<Symbol> {
    fn walk(list: &Value, depth: usize, out: &mut Vec<Symbol>) {
        for s in list.as_array().into_iter().flatten() {
            let range = if s["selectionRange"].is_object() {
                &s["selectionRange"]
            } else {
                &s["location"]["range"]
            };
            let (Some(name), Some((line, col))) = (s["name"].as_str(), pos(&range["start"])) else {
                continue;
            };
            out.push(Symbol {
                name: name.to_string(),
                kind: symbol_kind(s["kind"].as_u64().unwrap_or(0)).to_string(),
                depth,
                line,
                col,
            });
            walk(&s["children"], depth + 1, out);
        }
    }
    let mut out = vec![];
    walk(result, 0, &mut out);
    out
}

#[derive(Clone, Debug)]
pub struct CompletionItem {
    pub label: String,
    /// The text to insert. A snippet gives the label.
    pub insert: String,
    pub detail: String,
    /// The text to match against what the user typed. Defaults to `label`.
    pub filter: String,
    /// The sort key from the server, or empty when omitted.
    pub sort: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CompletionTrigger {
    Invoked,
    Character(char),
    Incomplete,
}

#[derive(Clone, Debug)]
pub struct Location {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
}

fn pos(v: &Value) -> Option<(usize, usize)> {
    Some((
        v["line"].as_u64()? as usize,
        v["character"].as_u64()? as usize,
    ))
}

pub fn parse_diagnostics(params: &Value) -> Option<(PathBuf, Vec<Diagnostic>)> {
    let path = uri_to_path(params["uri"].as_str()?)?;
    let items = params["diagnostics"].as_array()?;
    let list = items
        .iter()
        .filter_map(|d| {
            let (line, col) = pos(&d["range"]["start"])?;
            let (end_line, end_col) = pos(&d["range"]["end"]).unwrap_or((line, col));
            let severity = match d["severity"].as_u64() {
                Some(2) => Severity::Warning,
                Some(3) => Severity::Info,
                Some(4) => Severity::Hint,
                _ => Severity::Error,
            };
            Some(Diagnostic {
                line,
                col,
                end_line,
                end_col,
                severity,
                message: d["message"].as_str()?.to_string(),
                code: d.get("code").filter(|c| !c.is_null()).cloned(),
                source: d["source"].as_str().map(String::from),
            })
        })
        .collect();
    Some((path, list))
}

pub fn is_incomplete(result: &Value) -> bool {
    result["isIncomplete"].as_bool().unwrap_or(false)
}

pub fn parse_completion(result: &Value) -> Vec<CompletionItem> {
    let items = result.as_array().or_else(|| result["items"].as_array());
    items
        .into_iter()
        .flatten()
        .filter_map(|i| {
            let label = i["label"].as_str()?.to_string();
            let text = i["textEdit"]["newText"]
                .as_str()
                .or_else(|| i["insertText"].as_str())
                .unwrap_or(&label);
            let snippet = i["insertTextFormat"].as_u64() == Some(2);
            let filter = i["filterText"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(&label)
                .to_string();
            let sort = i["sortText"].as_str().unwrap_or("").to_string();
            Some(CompletionItem {
                insert: if snippet {
                    label.clone()
                } else {
                    text.to_string()
                },
                detail: i["detail"].as_str().unwrap_or("").to_string(),
                filter,
                sort,
                label,
            })
        })
        .collect()
}

pub fn parse_hover(result: &Value) -> Option<String> {
    fn text(v: &Value) -> Option<String> {
        match v {
            Value::String(s) => Some(s.clone()),
            Value::Array(a) => Some(a.iter().filter_map(text).collect::<Vec<_>>().join("\n\n")),
            Value::Object(_) => v["value"].as_str().map(String::from),
            _ => None,
        }
    }
    text(&result["contents"]).filter(|t| !t.trim().is_empty())
}

pub fn parse_locations(result: &Value) -> Vec<Location> {
    let one = |v: &Value| -> Option<Location> {
        let (uri, range) = match v["targetUri"].as_str() {
            Some(u) => (
                u,
                if v["targetSelectionRange"].is_object() {
                    &v["targetSelectionRange"]
                } else {
                    &v["targetRange"]
                },
            ),
            None => (v["uri"].as_str()?, &v["range"]),
        };
        let (line, col) = pos(&range["start"])?;
        Some(Location {
            path: uri_to_path(uri)?,
            line,
            col,
        })
    };
    match result {
        Value::Array(a) => a.iter().filter_map(one).collect(),
        Value::Object(_) => one(result).into_iter().collect(),
        _ => vec![],
    }
}

// ----- the client -----

pub enum Event {
    /// The server finished its start. Documents can be used now.
    Ready,
    Diagnostics {
        path: PathBuf,
        items: Vec<Diagnostic>,
    },
    Completion {
        id: u64,
        items: Vec<CompletionItem>,
        incomplete: bool,
    },
    Hover {
        id: u64,
        text: Option<String>,
    },
    Definition {
        id: u64,
        locations: Vec<Location>,
    },
    Format {
        id: u64,
        edits: Vec<TextEdit>,
    },
    References {
        id: u64,
        locations: Vec<Location>,
    },
    Rename {
        id: u64,
        edit: Vec<FileEdit>,
    },
    Actions {
        id: u64,
        actions: Vec<CodeAction>,
    },
    Symbols {
        id: u64,
        items: Vec<Symbol>,
    },
    /// The server answered a request with an error.
    Failed {
        id: u64,
        message: String,
    },
    /// The server stopped.
    Exited,
}

enum Kind {
    Init,
    Completion,
    Hover,
    Definition,
    Format,
    References,
    Rename,
    Actions,
    Symbols,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SyncKind {
    None,
    Full,
    Incremental,
}

pub struct Client {
    child: Child,
    tx: Sender<Value>,
    rx: Receiver<Value>,
    next_id: u64,
    pending: HashMap<u64, Kind>,
    ready: bool,
    dead: bool,
    sync: SyncKind,
    can_complete: bool,
    caps: Caps,
    trigger_chars: Vec<char>,
    /// Messages for a server that is not ready yet.
    queue: Vec<Value>,
}

impl Client {
    /// Start the server `command[0]` with the arguments `command[1..]`. `root` is the project folder.
    pub fn start(command: &[String], root: &Path) -> io::Result<Client> {
        Self::start_with(command, root, None)
    }

    /// Like `start`. `options` goes to the server as `initializationOptions`.
    pub fn start_with(
        command: &[String],
        root: &Path,
        options: Option<Value>,
    ) -> io::Result<Client> {
        let (prog, args) = command
            .split_first()
            .ok_or_else(|| io::Error::other("empty command"))?;
        let mut child = Command::new(prog)
            .args(args)
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("no stdin"))?;
        let mut out = BufReader::new(
            child
                .stdout
                .take()
                .ok_or_else(|| io::Error::other("no stdout"))?,
        );
        let (tx, rx) = channel();
        thread::spawn(move || {
            while let Ok(Some(msg)) = read_frame(&mut out) {
                if tx.send(msg).is_err() {
                    break;
                }
            }
        });
        let (tx, writes) = channel::<Value>();
        let log = std::env::var_os("ZEIN_LSP_LOG");
        thread::spawn(move || {
            for msg in writes {
                if let Some(log) = &log
                    && let Ok(mut f) = open_log(Path::new(log))
                {
                    let _ = writeln!(f, "{msg}");
                }
                if stdin.write_all(&frame(&msg)).is_err() {
                    break;
                }
            }
        });
        let mut c = Client {
            child,
            tx,
            rx,
            next_id: 1,
            pending: HashMap::new(),
            ready: false,
            dead: false,
            sync: SyncKind::None,
            can_complete: false,
            caps: Caps::default(),
            trigger_chars: vec![],
            queue: vec![],
        };
        let caps = json!({
            "textDocument": {
                "synchronization": {"didSave": true},
                "publishDiagnostics": {},
                "completion": {"completionItem": {"snippetSupport": false}},
                "hover": {"contentFormat": ["plaintext", "markdown"]},
                "definition": {"linkSupport": true},
                "references": {},
                "rename": {"prepareSupport": false},
                "formatting": {},
                "codeAction": {"codeActionLiteralSupport": {"codeActionKind": {"valueSet": ["quickfix", "refactor", "source"]}}},
                "documentSymbol": {"hierarchicalDocumentSymbolSupport": true}
            },
            "general": {"positionEncodings": ["utf-16"]}
        });
        let mut params = json!({"processId": std::process::id(), "rootUri": path_to_uri(root),
            "clientInfo": {"name": "zein"}, "capabilities": caps});
        if let Some(options) = options {
            params["initializationOptions"] = options;
        }
        c.request(Kind::Init, "initialize", params);
        Ok(c)
    }

    pub fn is_ready(&self) -> bool {
        self.ready && !self.dead
    }
    pub fn is_dead(&self) -> bool {
        self.dead
    }

    pub fn sync_kind(&self) -> SyncKind {
        self.sync
    }

    pub fn caps(&self) -> Caps {
        self.caps
    }

    pub fn can_complete(&self) -> bool {
        self.can_complete
    }

    pub fn trigger_characters(&self) -> &[char] {
        &self.trigger_chars
    }

    fn write(&mut self, msg: Value) {
        if self.tx.send(msg).is_err() {
            self.dead = true;
        }
    }

    fn send(&mut self, msg: Value) {
        if self.ready || msg["method"] == "initialize" {
            self.write(msg);
        } else {
            self.queue.push(msg);
        }
    }

    fn request(&mut self, kind: Kind, method: &str, params: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.pending.insert(id, kind);
        self.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        id
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    pub fn open(&mut self, path: &Path, lang_id: &str, version: i64, text: &str) {
        let doc = json!({"uri": path_to_uri(path), "languageId": lang_id, "version": version, "text": text});
        self.notify("textDocument/didOpen", json!({"textDocument": doc}));
    }

    /// Send the whole new text of a document.
    pub fn change(&mut self, path: &Path, version: i64, text: &str) {
        self.send_change(path, version, json!({"text": text}));
    }

    pub fn change_range(
        &mut self,
        path: &Path,
        version: i64,
        start: (usize, usize),
        end: (usize, usize),
        text: &str,
    ) {
        let point = |(line, col)| json!({"line": line, "character": col});
        let range = json!({"start": point(start), "end": point(end)});
        self.send_change(path, version, json!({"range": range, "text": text}));
    }

    fn send_change(&mut self, path: &Path, version: i64, change: Value) {
        let doc = json!({"uri": path_to_uri(path), "version": version});
        self.notify(
            "textDocument/didChange",
            json!({"textDocument": doc, "contentChanges": [change]}),
        );
    }

    pub fn save(&mut self, path: &Path) {
        self.notify(
            "textDocument/didSave",
            json!({"textDocument": {"uri": path_to_uri(path)}}),
        );
    }

    fn at(path: &Path, line: usize, col: usize) -> Value {
        json!({"textDocument": {"uri": path_to_uri(path)}, "position": {"line": line, "character": col}})
    }

    /// Ask for completions at a position (the column counts UTF-16 units). The answer is an `Event`.
    pub fn completion(&mut self, path: &Path, line: usize, col: usize) -> u64 {
        self.completion_with(path, line, col, CompletionTrigger::Invoked)
    }

    pub fn completion_with(
        &mut self,
        path: &Path,
        line: usize,
        col: usize,
        trigger: CompletionTrigger,
    ) -> u64 {
        let mut params = Self::at(path, line, col);
        params["context"] = match trigger {
            CompletionTrigger::Invoked => json!({"triggerKind": 1}),
            CompletionTrigger::Character(c) => {
                json!({"triggerKind": 2, "triggerCharacter": c.to_string()})
            }
            CompletionTrigger::Incomplete => json!({"triggerKind": 3}),
        };
        self.request(Kind::Completion, "textDocument/completion", params)
    }
    pub fn hover(&mut self, path: &Path, line: usize, col: usize) -> u64 {
        self.request(Kind::Hover, "textDocument/hover", Self::at(path, line, col))
    }
    pub fn definition(&mut self, path: &Path, line: usize, col: usize) -> u64 {
        self.request(
            Kind::Definition,
            "textDocument/definition",
            Self::at(path, line, col),
        )
    }

    /// Ask for the edits that format the whole file.
    pub fn format(&mut self, path: &Path, tab_size: usize, use_tabs: bool) -> u64 {
        let params = json!({"textDocument": {"uri": path_to_uri(path)}, "options": {"tabSize": tab_size, "insertSpaces": !use_tabs}});
        self.request(Kind::Format, "textDocument/formatting", params)
    }

    pub fn references(&mut self, path: &Path, line: usize, col: usize) -> u64 {
        let mut params = Self::at(path, line, col);
        params["context"] = json!({"includeDeclaration": true});
        self.request(Kind::References, "textDocument/references", params)
    }

    pub fn rename(&mut self, path: &Path, line: usize, col: usize, new_name: &str) -> u64 {
        let mut params = Self::at(path, line, col);
        params["newName"] = json!(new_name);
        self.request(Kind::Rename, "textDocument/rename", params)
    }

    pub fn symbols(&mut self, path: &Path) -> u64 {
        self.request(
            Kind::Symbols,
            "textDocument/documentSymbol",
            json!({"textDocument": {"uri": path_to_uri(path)}}),
        )
    }

    /// Ask for the fixes and refactorings for a range. `problems` are the diagnostics that touch the range.
    pub fn code_actions(
        &mut self,
        path: &Path,
        start: (usize, usize),
        end: (usize, usize),
        problems: &[Diagnostic],
    ) -> u64 {
        let point = |(line, col): (usize, usize)| json!({"line": line, "character": col});
        let params = json!({
            "textDocument": {"uri": path_to_uri(path)},
            "range": {"start": point(start), "end": point(end)},
            "context": {"diagnostics": problems.iter().map(Diagnostic::to_json).collect::<Vec<_>>()},
        });
        self.request(Kind::Actions, "textDocument/codeAction", params)
    }

    /// Handle the messages that have come in.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut events = vec![];
        loop {
            match self.rx.try_recv() {
                Ok(msg) => self.handle(msg, &mut events),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !self.dead {
                        self.dead = true;
                    }
                    events.push(Event::Exited);
                    break;
                }
            }
        }
        events
    }

    fn handle(&mut self, msg: Value, events: &mut Vec<Event>) {
        let id = msg.get("id").cloned();
        match (msg["method"].as_str(), id) {
            // A request from the server. It waits for an answer.
            (Some(method), Some(id)) => {
                let result = if method == "workspace/configuration" {
                    json!(vec![
                        Value::Null;
                        msg["params"]["items"].as_array().map_or(0, Vec::len)
                    ])
                } else {
                    Value::Null
                };
                self.write(json!({"jsonrpc": "2.0", "id": id, "result": result}));
            }
            (Some("textDocument/publishDiagnostics"), None) => {
                if let Some((path, items)) = parse_diagnostics(&msg["params"]) {
                    events.push(Event::Diagnostics { path, items });
                }
            }
            (Some(_), None) => {}
            (None, Some(id)) => {
                let Some(id) = id.as_u64() else { return };
                let result = &msg["result"];
                let kind = self.pending.remove(&id);
                if let (
                    Some(
                        Kind::Format
                        | Kind::References
                        | Kind::Rename
                        | Kind::Actions
                        | Kind::Symbols,
                    ),
                    Some(error),
                ) = (&kind, msg.get("error"))
                {
                    let message = error["message"]
                        .as_str()
                        .unwrap_or("The server refused the request.")
                        .to_string();
                    events.push(Event::Failed { id, message });
                    return;
                }
                match kind {
                    Some(Kind::Init) => {
                        if msg.get("error").is_some() {
                            self.dead = true;
                            events.push(Event::Exited);
                            return;
                        }
                        let sync = &result["capabilities"]["textDocumentSync"];
                        self.sync = match sync.as_u64().or_else(|| sync["change"].as_u64()) {
                            Some(1) => SyncKind::Full,
                            Some(2) => SyncKind::Incremental,
                            _ => SyncKind::None,
                        };
                        let comp = &result["capabilities"]["completionProvider"];
                        self.can_complete = comp.is_object() || comp.as_bool() == Some(true);
                        self.trigger_chars = comp["triggerCharacters"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| {
                                let mut chars = v.as_str()?.chars();
                                let c = chars.next()?;
                                chars.next().is_none().then_some(c)
                            })
                            .collect();
                        let has = |name: &str| {
                            let v = &result["capabilities"][name];
                            v.is_object() || v.as_bool() == Some(true)
                        };
                        self.caps = Caps {
                            format: has("documentFormattingProvider"),
                            rename: has("renameProvider"),
                            references: has("referencesProvider"),
                            actions: has("codeActionProvider"),
                            symbols: has("documentSymbolProvider"),
                        };
                        self.ready = true;
                        self.write(
                            json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}),
                        );
                        for m in std::mem::take(&mut self.queue) {
                            self.write(m);
                        }
                        events.push(Event::Ready);
                    }
                    Some(Kind::Completion) => events.push(Event::Completion {
                        id,
                        items: parse_completion(result),
                        incomplete: is_incomplete(result),
                    }),
                    Some(Kind::Hover) => events.push(Event::Hover {
                        id,
                        text: parse_hover(result),
                    }),
                    Some(Kind::Definition) => events.push(Event::Definition {
                        id,
                        locations: parse_locations(result),
                    }),
                    Some(Kind::Format) => events.push(Event::Format {
                        id,
                        edits: parse_text_edits(result),
                    }),
                    Some(Kind::References) => events.push(Event::References {
                        id,
                        locations: parse_locations(result),
                    }),
                    Some(Kind::Rename) => events.push(Event::Rename {
                        id,
                        edit: parse_workspace_edit(result),
                    }),
                    Some(Kind::Actions) => events.push(Event::Actions {
                        id,
                        actions: parse_code_actions(result),
                    }),
                    Some(Kind::Symbols) => events.push(Event::Symbols {
                        id,
                        items: parse_symbols(result),
                    }),
                    None => {}
                }
            }
            (None, None) => {}
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if self.ready && !self.dead {
            self.write(json!({"jsonrpc": "2.0", "method": "exit"}));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Open the file of `ZEIN_LSP_LOG`. It holds all the text of the documents, so only the user may read it.
fn open_log(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn the_log_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("zein-lsp-log-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        drop(open_log(&path).unwrap());
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(mode & 0o077, 0);
    }

    #[test]
    fn a_server_that_fails_to_start_gives_an_exited_event() {
        let body = r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":"no typescript"}}"#;
        let script = format!(
            "printf 'Content-Length: {}\\r\\n\\r\\n{body}'; sleep 5",
            body.len()
        );
        let cmd = ["sh".to_string(), "-c".to_string(), script];
        let mut client = Client::start(&cmd, Path::new(".")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut events = vec![];
        while events.is_empty() && Instant::now() < deadline {
            events = client.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            events.iter().any(|e| matches!(e, Event::Exited)),
            "got {} events",
            events.len()
        );
        assert!(client.is_dead());
    }

    #[test]
    fn init_reads_completion_capabilities_and_sends_trigger_context() {
        let init = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"textDocumentSync":2,"completionProvider":{"triggerCharacters":[".",":","multi"]}}}}"#;
        let comp = r#"{"jsonrpc":"2.0","id":2,"result":{"isIncomplete":true,"items":[{"label":"Println","filterText":"Println","sortText":"0"}]}}"#;
        let script = format!(
            concat!(
                "printf 'Content-Length: {}\\r\\n\\r\\n{}'; ",
                "while IFS= read -r h; do ",
                "  h=${{h%$(printf '\\r')}}; ",
                "  case \"$h\" in Content-Length:*) len=${{h#Content-Length: }};; ",
                "  '') body=$(dd bs=1 count=\"$len\" 2>/dev/null); ",
                "      case \"$body\" in *'\"triggerKind\":2'*'\"triggerCharacter\":\".\"'*|*'\"triggerCharacter\":\".\"'*'\"triggerKind\":2'*) ",
                "          printf 'Content-Length: {}\\r\\n\\r\\n{}'; break;; esac;; ",
                "  esac; ",
                "done; sleep 5"
            ),
            init.len(),
            init,
            comp.len(),
            comp
        );
        let cmd = ["sh".to_string(), "-c".to_string(), script];
        let mut client = Client::start(&cmd, Path::new(".")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut ready = false;
        while !ready && Instant::now() < deadline {
            for e in client.poll() {
                if matches!(e, Event::Ready) {
                    ready = true;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ready);
        assert!(client.can_complete());
        assert_eq!(client.trigger_characters(), &['.', ':']);
        let id =
            client.completion_with(Path::new("/a.go"), 1, 2, CompletionTrigger::Character('.'));
        let mut got = None;
        while got.is_none() && Instant::now() < deadline {
            for e in client.poll() {
                if let Event::Completion {
                    id: got_id,
                    items,
                    incomplete,
                } = e
                {
                    got = Some((got_id, items, incomplete));
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (got_id, items, incomplete) = got.expect("completion event");
        assert_eq!(got_id, id);
        assert!(incomplete);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].label, "Println");
    }

    fn client() -> Client {
        Client::start(
            &["sh".to_string(), "-c".to_string(), "sleep 3".to_string()],
            Path::new("."),
        )
        .unwrap()
    }

    #[test]
    fn text_edits_read_the_lsp_ranges() {
        let result = json!([
            {"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}}, "newText": "xy"},
            {"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "// "},
            {"newText": "no range"}
        ]);
        let edits = parse_text_edits(&result);
        assert_eq!(edits.len(), 2);
        assert_eq!(
            (edits[0].start, edits[0].end, edits[0].text.as_str()),
            ((1, 2), (1, 5), "xy")
        );
        assert!(parse_text_edits(&Value::Null).is_empty());
    }

    #[test]
    fn workspace_edits_read_both_forms_and_skip_file_operations() {
        let a = if cfg!(windows) {
            "file:///C:/a.rs"
        } else {
            "file:///tmp/a.rs"
        };
        let edit = |t: &str| json!([{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": t}]);
        let changes = json!({"changes": {a: edit("one")}});
        let files = parse_workspace_edit(&changes);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].edits[0].text, "one");
        let docs = json!({"documentChanges": [
            {"textDocument": {"uri": a, "version": 1}, "edits": edit("two")},
            {"kind": "rename", "oldUri": a, "newUri": a},
        ]});
        let files = parse_workspace_edit(&docs);
        assert_eq!((files.len(), files[0].edits[0].text.as_str()), (1, "two"));
        assert!(parse_workspace_edit(&Value::Null).is_empty());
    }

    #[test]
    fn code_actions_keep_only_the_ones_with_an_edit() {
        let uri = "file:///tmp/a.rs";
        let edit = json!({"changes": {uri: [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 0}}, "newText": "use x;\n"}]}});
        let result = json!([
            {"title": "Import x", "kind": "quickfix", "edit": edit, "isPreferred": true},
            {"title": "Run a command", "command": {"title": "x", "command": "do.it"}},
            {"title": "Only a command", "command": "plain"},
            {"title": "Refactor", "kind": "refactor", "edit": edit},
        ]);
        let actions = parse_code_actions(&result);
        assert_eq!(
            actions.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(),
            ["Import x", "Refactor"]
        );
        assert!(actions[0].preferred && !actions[1].preferred);
    }

    #[test]
    fn symbols_flatten_a_tree_and_a_flat_list() {
        let tree = json!([
            {"name": "Foo", "kind": 5, "range": {"start": {"line": 0, "character": 0}, "end": {"line": 9, "character": 0}},
             "selectionRange": {"start": {"line": 0, "character": 7}, "end": {"line": 0, "character": 10}},
             "children": [{"name": "bar", "kind": 6, "range": {"start": {"line": 2, "character": 2}, "end": {"line": 3, "character": 0}},
                           "selectionRange": {"start": {"line": 2, "character": 6}, "end": {"line": 2, "character": 9}}}]}
        ]);
        let items = parse_symbols(&tree);
        assert_eq!(
            items
                .iter()
                .map(|s| (s.name.as_str(), s.kind.as_str(), s.depth, s.line, s.col))
                .collect::<Vec<_>>(),
            [("Foo", "class", 0, 0, 7), ("bar", "method", 1, 2, 6)]
        );
        let flat = json!([{"name": "main", "kind": 12, "location": {"uri": "file:///tmp/a.rs",
            "range": {"start": {"line": 4, "character": 3}, "end": {"line": 6, "character": 0}}}}]);
        let items = parse_symbols(&flat);
        assert_eq!(
            (
                items[0].name.as_str(),
                items[0].kind.as_str(),
                items[0].line,
                items[0].col
            ),
            ("main", "function", 4, 3)
        );
    }

    #[test]
    fn the_answers_of_the_new_requests_become_events() {
        let mut c = client();
        let mut events = vec![];
        let id = c.format(Path::new("/tmp/a.rs"), 4, false);
        c.handle(json!({"jsonrpc": "2.0", "id": id, "result": [{"range": {"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}}, "newText": "x"}]}), &mut events);
        assert!(
            matches!(&events[0], Event::Format { id: i, edits } if *i == id && edits.len() == 1)
        );
        events.clear();
        let id = c.references(Path::new("/tmp/a.rs"), 0, 0);
        c.handle(json!({"jsonrpc": "2.0", "id": id, "result": [{"uri": "file:///tmp/b.rs", "range": {"start": {"line": 3, "character": 1}, "end": {"line": 3, "character": 2}}}]}), &mut events);
        assert!(
            matches!(&events[0], Event::References { locations, .. } if locations.len() == 1 && locations[0].line == 3)
        );
        events.clear();
        let id = c.rename(Path::new("/tmp/a.rs"), 0, 0, "new");
        c.handle(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32602, "message": "cannot rename this"}}), &mut events);
        assert!(
            matches!(&events[0], Event::Failed { id: i, message } if *i == id && message == "cannot rename this")
        );
        events.clear();
        let id = c.symbols(Path::new("/tmp/a.rs"));
        c.handle(
            json!({"jsonrpc": "2.0", "id": id, "result": null}),
            &mut events,
        );
        assert!(matches!(&events[0], Event::Symbols { items, .. } if items.is_empty()));
        events.clear();
        let id = c.code_actions(Path::new("/tmp/a.rs"), (0, 0), (0, 3), &[]);
        c.handle(
            json!({"jsonrpc": "2.0", "id": id, "result": []}),
            &mut events,
        );
        assert!(matches!(&events[0], Event::Actions { actions, .. } if actions.is_empty()));
    }

    #[test]
    fn a_diagnostic_goes_back_to_the_server_with_its_code() {
        let params = json!({"uri": "file:///tmp/a.rs", "diagnostics": [
            {"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 4}}, "severity": 1, "code": 2304, "source": "ts", "message": "Cannot find name"}]});
        let (_, list) = parse_diagnostics(&params).unwrap();
        let back = list[0].to_json();
        assert_eq!(back["code"], 2304);
        assert_eq!(back["range"]["start"]["character"], 2);
        assert_eq!(back["message"], "Cannot find name");
        assert_eq!(back["source"], "ts");
    }

    #[test]
    fn the_server_says_what_it_can_do() {
        let mut c = client();
        let mut events = vec![];
        c.handle(json!({"jsonrpc": "2.0", "id": 1, "result": {"capabilities": {
            "documentFormattingProvider": true, "renameProvider": {"prepareProvider": true},
            "referencesProvider": false, "codeActionProvider": {"codeActionKinds": ["quickfix"]}, "documentSymbolProvider": true}}}), &mut events);
        let caps = c.caps();
        assert!(caps.format && caps.rename && caps.actions && caps.symbols);
        assert!(!caps.references);
    }
}
