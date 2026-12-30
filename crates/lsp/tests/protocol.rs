use serde_json::json;
use std::path::{Path, PathBuf};
use zein_lsp::*;

#[test]
fn a_frame_has_a_length_header() {
    let msg = json!({"jsonrpc": "2.0", "method": "x"});
    let bytes = frame(&msg);
    let text = String::from_utf8(bytes.clone()).unwrap();
    let (head, body) = text.split_once("\r\n\r\n").unwrap();
    assert_eq!(head, format!("Content-Length: {}", body.len()));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(body).unwrap(),
        msg
    );
}

#[test]
fn frames_are_read_one_after_the_other_even_with_other_headers_and_utf8() {
    let a = json!({"id": 1, "text": "héllo"});
    let b = json!({"id": 2});
    let mut bytes = frame(&a);
    let mut second = b"Content-Type: application/vscode-jsonrpc; charset=utf-8\r\n".to_vec();
    second.extend(frame(&b));
    bytes.extend(second);
    let mut r = std::io::BufReader::new(&bytes[..]);
    assert_eq!(read_frame(&mut r).unwrap(), Some(a));
    assert_eq!(read_frame(&mut r).unwrap(), Some(b));
    assert_eq!(read_frame(&mut r).unwrap(), None); // end of the stream
}

#[test]
fn a_broken_frame_is_an_error_not_a_panic() {
    let mut r = std::io::BufReader::new(&b"Content-Length: 5\r\n\r\n{bad"[..]);
    assert!(read_frame(&mut r).is_err());
    let mut r = std::io::BufReader::new(&b"Content-Length: nope\r\n\r\n"[..]);
    assert!(read_frame(&mut r).is_err());
}

#[test]
fn uri_and_path_convert_both_ways() {
    let p = Path::new("/tmp/my project/é.rs");
    let uri = path_to_uri(p);
    assert_eq!(uri, "file:///tmp/my%20project/%C3%A9.rs");
    assert_eq!(uri_to_path(&uri), Some(PathBuf::from(p)));
    assert_eq!(uri_to_path("http://x"), None);
}

#[test]
fn columns_convert_between_chars_and_utf16() {
    let line = "a😀b"; // the emoji is 1 char and 2 UTF-16 units
    assert_eq!(utf16_col(line, 0), 0);
    assert_eq!(utf16_col(line, 2), 3);
    assert_eq!(utf16_col(line, 3), 4);
    assert_eq!(char_col(line, 3), 2);
    assert_eq!(char_col(line, 2), 1); // inside a pair: round down
    assert_eq!(char_col(line, 99), 3); // past the end
}

#[test]
fn diagnostics_are_parsed() {
    let params = json!({"uri": "file:///a/b.rs", "diagnostics": [
        {"range": {"start": {"line": 1, "character": 2}, "end": {"line": 1, "character": 5}},
         "severity": 1, "message": "bad thing"},
        {"range": {"start": {"line": 3, "character": 0}, "end": {"line": 4, "character": 1}}, "message": "no severity"}
    ]});
    let (path, items) = parse_diagnostics(&params).unwrap();
    assert_eq!(path, Path::new("/a/b.rs"));
    assert_eq!(items.len(), 2);
    assert_eq!(
        (
            items[0].line,
            items[0].col,
            items[0].end_line,
            items[0].end_col
        ),
        (1, 2, 1, 5)
    );
    assert_eq!(items[0].severity, Severity::Error);
    assert_eq!(items[0].message, "bad thing");
    assert_eq!(items[1].severity, Severity::Error); // the default
    assert!(parse_diagnostics(&json!({})).is_none());
}

#[test]
fn completion_accepts_a_list_or_an_object_and_plain_or_edit_text() {
    let list = json!([{"label": "foo", "detail": "fn()"}, {"label": "bar", "insertText": "bar()"}]);
    let items = parse_completion(&list);
    assert_eq!(
        (
            items[0].label.as_str(),
            items[0].insert.as_str(),
            items[0].detail.as_str()
        ),
        ("foo", "foo", "fn()")
    );
    assert_eq!(items[1].insert, "bar()");
    let obj = json!({"isIncomplete": false, "items": [{"label": "x", "textEdit": {"newText": "xyz", "range": {}}}]});
    assert_eq!(parse_completion(&obj)[0].insert, "xyz");
    assert!(parse_completion(&json!(null)).is_empty());
}

#[test]
fn snippets_fall_back_to_the_label() {
    let items = parse_completion(
        &json!([{"label": "println!", "insertText": "println!(\"$1\")$0", "insertTextFormat": 2}]),
    );
    assert_eq!(items[0].insert, "println!");
}

#[test]
fn completion_reads_filter_sort_and_incomplete_flag() {
    let obj = json!({
        "isIncomplete": true,
        "items": [
            {"label": "push_str(…)", "filterText": "push_str", "sortText": "0001", "insertText": "push_str"},
            {"label": "plain", "filterText": ""}
        ]
    });
    assert!(is_incomplete(&obj));
    assert!(!is_incomplete(&json!([])));
    let items = parse_completion(&obj);
    assert_eq!(items[0].filter, "push_str");
    assert_eq!(items[0].sort, "0001");
    assert_eq!(items[1].filter, "plain");
    assert_eq!(items[1].sort, "");
}

#[test]
fn hover_text_comes_from_any_content_shape() {
    assert_eq!(
        parse_hover(&json!({"contents": "plain"})).as_deref(),
        Some("plain")
    );
    assert_eq!(
        parse_hover(&json!({"contents": {"kind": "markdown", "value": "**b**"}})).as_deref(),
        Some("**b**")
    );
    assert_eq!(
        parse_hover(&json!({"contents": [{"language": "rust", "value": "fn a()"}, "doc"]}))
            .as_deref(),
        Some("fn a()\n\ndoc")
    );
    assert_eq!(parse_hover(&json!(null)), None);
    assert_eq!(parse_hover(&json!({"contents": ""})), None);
}

#[test]
fn definition_accepts_location_list_and_link() {
    let one = json!({"uri": "file:///a.rs", "range": {"start": {"line": 4, "character": 1}, "end": {"line": 4, "character": 3}}});
    let l = parse_locations(&one);
    assert_eq!(
        (l[0].path.as_path(), l[0].line, l[0].col),
        (Path::new("/a.rs"), 4, 1)
    );
    let link = json!([{"targetUri": "file:///b.rs", "targetSelectionRange": {"start": {"line": 7, "character": 2}, "end": {"line": 7, "character": 4}}, "targetRange": {"start": {"line": 6, "character": 0}, "end": {"line": 9, "character": 0}}}]);
    let l = parse_locations(&link);
    assert_eq!(
        (l[0].path.as_path(), l[0].line, l[0].col),
        (Path::new("/b.rs"), 7, 2)
    );
    assert!(parse_locations(&json!(null)).is_empty());
}
