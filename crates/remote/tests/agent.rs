//! The helper program and its client, joined by an in-process pipe. No SSH and no server are needed.

use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::mpsc,
    thread,
};
use zein_remote::{Client, Kind, Target, serve, shell_quote, wire};

/// The reading end of a pipe between two threads.
struct PipeReader(mpsc::Receiver<Vec<u8>>, Vec<u8>);

/// The writing end of a pipe between two threads.
struct PipeWriter(mpsc::Sender<Vec<u8>>);

impl Read for PipeReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.1.is_empty() {
            match self.0.recv() {
                Ok(v) => self.1 = v,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.1.len());
        buf[..n].copy_from_slice(&self.1[..n]);
        self.1.drain(..n);
        Ok(n)
    }
}

impl Write for PipeWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .send(buf.to_vec())
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn pipe() -> (PipeWriter, PipeReader) {
    let (tx, rx) = mpsc::channel();
    (PipeWriter(tx), PipeReader(rx, vec![]))
}

/// A client that talks to a helper thread whose root is `root`.
fn channel(root: &Path) -> Client<PipeReader, PipeWriter> {
    let (to_agent, agent_in) = pipe();
    let (agent_out, from_agent) = pipe();
    let root = root.to_path_buf();
    thread::spawn(move || {
        let _ = serve(&root, agent_in, agent_out);
    });
    Client::new(from_agent, to_agent).unwrap()
}

#[test]
fn the_helper_says_hello_with_its_version_and_its_root() {
    let dir = tempfile::tempdir().unwrap();
    let c = channel(dir.path());
    assert_eq!(c.hello().version, zein_remote::VERSION);
    assert_eq!(
        Path::new(&c.hello().root),
        dir.path().canonicalize().unwrap()
    );
}

#[test]
fn it_lists_stats_reads_and_writes() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    let mut c = channel(dir.path());
    let mut names: Vec<_> = c
        .list(".")
        .unwrap()
        .into_iter()
        .map(|e| (e.name, e.kind))
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            ("a.txt".to_string(), Kind::File),
            ("sub".to_string(), Kind::Dir)
        ]
    );
    let st = c.stat("a.txt").unwrap();
    assert_eq!((st.kind, st.size), (Kind::File, 4));
    assert_eq!(c.read("a.txt").unwrap().0, b"one\n");
    let saved = c.write("new/b.txt", b"two\n", None).unwrap();
    assert_eq!(fs::read(dir.path().join("new/b.txt")).unwrap(), b"two\n");
    assert_eq!(c.stat("new/b.txt").unwrap().mtime, saved);
}

#[test]
fn a_save_fails_when_the_file_changed_on_the_server() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "v1").unwrap();
    let mut c = channel(dir.path());
    let (_, mtime) = c.read("a.txt").unwrap();
    // Someone else writes the file after the editor read it.
    let file = fs::File::options()
        .write(true)
        .open(dir.path().join("a.txt"))
        .unwrap();
    file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(60))
        .unwrap();
    let err = c.write("a.txt", b"mine", Some(mtime)).unwrap_err();
    assert!(err.to_string().contains("changed"), "{err}");
    assert_eq!(
        fs::read(dir.path().join("a.txt")).unwrap(),
        b"v1",
        "the file stays as it was"
    );
    // With the new time the save works.
    let (_, now) = c.read("a.txt").unwrap();
    c.write("a.txt", b"mine", Some(now)).unwrap();
    assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"mine");
}

#[test]
fn a_save_leaves_no_temporary_file_and_keeps_the_mode() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("run.sh");
    fs::write(&file, "old").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o750)).unwrap();
    let mut c = channel(dir.path());
    c.write("run.sh", b"new", None).unwrap();
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o750
    );
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
}

#[test]
fn a_path_cannot_leave_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir(&root).unwrap();
    fs::write(dir.path().join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(dir.path().join("secret.txt"), root.join("link.txt")).unwrap();
    std::os::unix::fs::symlink(dir.path(), root.join("up")).unwrap();
    let mut c = channel(&root);
    for bad in [
        "../secret.txt",
        "a/../../secret.txt",
        "/etc/passwd",
        "link.txt",
        "up/secret.txt",
    ] {
        let err = c.read(bad).unwrap_err();
        assert!(err.to_string().contains("outside"), "{bad}: {err}");
        assert!(c.write(bad, b"x", None).is_err(), "{bad}");
    }
    assert!(c.list("..").is_err());
    assert_eq!(fs::read(dir.path().join("secret.txt")).unwrap(), b"secret");
    // An absolute path inside the root is fine.
    fs::write(root.join("ok.txt"), "ok").unwrap();
    assert_eq!(
        c.read(root.join("ok.txt").to_str().unwrap()).unwrap().0,
        b"ok"
    );
}

#[test]
fn a_file_that_is_too_big_is_refused_and_the_session_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let big = fs::File::create(dir.path().join("big.bin")).unwrap();
    big.set_len(wire::MAX_BLOB as u64 + 1).unwrap();
    fs::write(dir.path().join("small.txt"), "s").unwrap();
    let mut c = channel(dir.path());
    assert!(
        c.read("big.bin")
            .unwrap_err()
            .to_string()
            .contains("too big")
    );
    assert_eq!(c.read("small.txt").unwrap().0, b"s");
}

#[test]
fn a_frame_that_is_too_big_is_refused() {
    let mut bytes = (wire::MAX_FRAME as u32 + 1).to_be_bytes().to_vec();
    bytes.extend([0; 16]);
    let err = wire::read_frame(&mut bytes.as_slice()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    // A clean end of the stream is not an error.
    assert!(wire::read_frame(&mut [].as_slice()).unwrap().is_none());
    // A cut frame is an error.
    assert!(wire::read_frame(&mut [0, 0, 0, 9, b'{'].as_slice()).is_err());
}

#[test]
fn a_target_has_a_user_a_host_and_an_absolute_path() {
    let t = Target::parse("ana@build-1.example.com:/srv/app").unwrap();
    assert_eq!(
        (t.user.as_deref(), t.host.as_str(), t.path.as_str()),
        (Some("ana"), "build-1.example.com", "/srv/app")
    );
    assert_eq!(t.to_string(), "ana@build-1.example.com:/srv/app");
    assert_eq!(Target::parse("box:/a b/c").unwrap().path, "/a b/c");
    assert_eq!(Target::parse("[::1]:/x").unwrap().host, "::1");
    assert_eq!(Target::parse("host:/").unwrap().path, "/");
    assert_eq!(Target::parse("host:~/proj").unwrap().path, "~/proj");
}

#[test]
fn a_target_cannot_become_an_option_of_ssh() {
    for bad in [
        "-oProxyCommand=touch /tmp/x:/p",
        "-v@host:/p",
        "ana@-oProxyCommand=x:/p",
        "host",
        "host:",
        "host:relative/path",
        ":/p",
        "@host:/p",
        "a b@host:/p",
        "ho st:/p",
        "host;rm:/p",
        "host`id`:/p",
        "host$(id):/p",
        "host:/p\nrm",
        "ho\0st:/p",
    ] {
        assert!(Target::parse(bad).is_err(), "{bad:?} must be refused");
    }
}

#[test]
fn the_ssh_command_keeps_the_host_after_the_double_dash_and_checks_host_keys() {
    let t = Target::parse("ana@box:/srv/it's here").unwrap();
    let args = t.ssh_args("zein-agent");
    let at = args.iter().position(|a| a == "--").unwrap();
    assert_eq!(args[at + 1], "ana@box", "the host comes right after --");
    assert!(
        args.windows(2)
            .any(|w| w == ["-o", "BatchMode=yes"] || w == ["-o", "ClearAllForwardings=yes"])
    );
    assert!(
        !args
            .iter()
            .any(|a| a.contains("StrictHostKeyChecking=no") || a.contains("UserKnownHostsFile")),
        "host key checks stay on"
    );
    assert!(args.contains(&"-T".to_string()));
    let remote = args.last().unwrap();
    assert!(remote.contains(r"'/srv/it'\''s here'"), "{remote}");
}

#[test]
fn quoting_keeps_a_string_as_one_word_for_the_shell() {
    assert_eq!(shell_quote("plain"), "'plain'");
    assert_eq!(shell_quote("it's"), r"'it'\''s'");
    assert_eq!(shell_quote("$(id) `id` ; &"), "'$(id) `id` ; &'");
    // The real shell agrees.
    for s in ["a b", "it's", "$HOME", "`x`", "a\"b", "-n", "~"] {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", shell_quote(s)))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), s);
    }
}

/// What a helper writes: the magic line, and then the answer to hello.
fn greeting(version: u64) -> Vec<u8> {
    let mut out = zein_remote::MAGIC.to_vec();
    wire::write_frame(&mut out, &serde_json::json!({"ok": true, "version": version, "root": "/r", "os": "linux", "arch": "x86_64"})).unwrap();
    out
}

#[test]
fn a_login_banner_before_the_helper_starts_is_skipped() {
    let mut stream = b"Welcome to the server!\nLast login: today\n".to_vec();
    stream.extend(greeting(zein_remote::VERSION));
    let c = Client::new(stream.as_slice(), io::sink()).unwrap();
    assert_eq!(
        (c.hello().os.as_str(), c.hello().arch.as_str()),
        ("linux", "x86_64")
    );
}

#[test]
fn a_stream_without_the_helper_is_an_error_and_not_an_endless_wait() {
    assert!(Client::new(&b"Permission denied (publickey).\n"[..], io::sink()).is_err());
    let junk = vec![b'x'; 200_000];
    assert!(Client::new(junk.as_slice(), io::sink()).is_err());
}

#[test]
fn a_helper_with_another_version_is_refused() {
    let err = Client::new(greeting(zein_remote::VERSION + 1).as_slice(), io::sink())
        .err()
        .unwrap();
    assert!(err.to_string().contains("version"), "{err}");
}

#[test]
fn a_helper_that_sends_a_wrong_name_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let mut stream = greeting(zein_remote::VERSION);
    wire::write_frame(
        &mut stream,
        &serde_json::json!({"ok": true, "entries": [{"name": "../../etc/passwd", "kind": "file"}]}),
    )
    .unwrap();
    let mut c = Client::new(stream.as_slice(), io::sink()).unwrap();
    assert!(c.list(".").unwrap_err().to_string().contains("wrong"));
    drop(dir);
}

#[test]
fn an_address_in_brackets_can_have_a_user() {
    let t = Target::parse("ana@[fe80::1]:/srv").unwrap();
    assert_eq!(
        (t.user.as_deref(), t.host.as_str()),
        (Some("ana"), "fe80::1")
    );
    assert_eq!(t.to_string(), "ana@[fe80::1]:/srv");
    assert!(Target::parse("[::1:/x").is_err());
    assert!(Target::parse("[-x]:/p").is_err());
}
