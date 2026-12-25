use std::fs;
use zen_plugin::{Action, Host, Snapshot};

fn snap(text: &str, selection: Option<&str>) -> Snapshot {
    Snapshot {
        text: text.into(),
        selection: selection.map(String::from),
        path: Some("/p/a.rs".into()),
        line: 2,
        col: 5,
    }
}

fn host(src: &str) -> Host {
    let mut h = Host::new();
    h.load_source("test.lua", src).unwrap();
    h
}

#[test]
fn plugins_register_commands() {
    let h = host("zen.command('Say hi', function() end)\nzen.command('Other', function() end)");
    assert_eq!(h.commands(), ["Say hi", "Other"]);
}

#[test]
fn a_command_reads_the_buffer_and_queues_actions() {
    let mut h = host(
        "zen.command('Shout', function()\n local t = zen.buffer.selection() or zen.buffer.text()\n zen.buffer.insert(t:upper())\n zen.notify('done')\nend)",
    );
    let a = h.run("Shout", &snap("abc", Some("xy"))).unwrap();
    assert_eq!(
        a,
        [Action::Insert("XY".into()), Action::Notify("done".into())]
    );
    let a = h.run("Shout", &snap("abc", None)).unwrap();
    assert_eq!(a[0], Action::Insert("ABC".into()));
}

#[test]
fn the_buffer_api_gives_path_and_cursor() {
    let mut h = host(
        "zen.command('Info', function()\n local l, c = zen.buffer.cursor()\n zen.notify(zen.buffer.path() .. ':' .. l .. ':' .. c)\nend)",
    );
    assert_eq!(
        h.run("Info", &snap("", None)).unwrap(),
        [Action::Notify("/p/a.rs:2:5".into())]
    );
}

#[test]
fn hooks_run_on_events() {
    let mut h = host(
        "zen.on('save', function(path) zen.notify('saved ' .. path) end)\nzen.on('save', function() zen.buffer.insert('!') end)",
    );
    let a = h.fire("save", &snap("", None), Some("a.rs"));
    assert_eq!(
        a,
        [
            Action::Notify("saved a.rs".into()),
            Action::Insert("!".into())
        ]
    );
    assert!(h.fire("open", &snap("", None), None).is_empty());
}

#[test]
fn errors_do_not_stop_the_editor() {
    let mut h = host(
        "zen.command('Boom', function() error('bad thing') end)\nzen.on('save', function() error('hook') end)",
    );
    let e = h.run("Boom", &snap("", None)).unwrap_err();
    assert!(e.contains("bad thing"), "{e}");
    assert!(h.run("Nope", &snap("", None)).is_err());
    // A failing hook gives a notice, not a panic.
    let a = h.fire("save", &snap("", None), None);
    assert!(
        matches!(&a[..], [Action::Notify(m)] if m.contains("hook")),
        "{a:?}"
    );
}

#[test]
fn a_folder_of_plugins_loads_even_if_one_is_broken() {
    let dir = std::env::temp_dir().join(format!("zen-plugins-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("a_good.lua"),
        "zen.command('Good', function() end)",
    )
    .unwrap();
    fs::write(dir.join("b_syntax.lua"), "this is not lua").unwrap();
    fs::write(dir.join("c_runtime.lua"), "error('at load')").unwrap();
    fs::write(dir.join("notes.txt"), "ignored").unwrap();
    let mut h = Host::new();
    let errors = h.load_dir(&dir);
    assert_eq!(h.commands(), ["Good"]);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(
        errors[0].contains("b_syntax.lua") && errors[1].contains("c_runtime.lua"),
        "{errors:?}"
    );
    assert!(Host::new().load_dir(&dir.join("missing")).is_empty());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_zen_table_reports_the_version() {
    let mut h = host("zen.command('V', function() zen.notify(zen.version) end)");
    let a = h.run("V", &snap("", None)).unwrap();
    assert!(matches!(&a[..], [Action::Notify(v)] if !v.is_empty()));
}
