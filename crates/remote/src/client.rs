//! The editor side. A [`Client`] sends one request at a time and waits for the answer. It does not trust the
//! helper: it checks every answer.

use crate::{Kind, MAGIC, VERSION, wire};
use serde_json::{Value, json};
use std::io::{self, Read, Write};

#[derive(Clone, Debug)]
pub struct Hello {
    pub version: u64,
    pub root: String,
    pub os: String,
    pub arch: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stat {
    pub kind: Kind,
    pub size: u64,
    /// Nanoseconds since 1970.
    pub mtime: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub name: String,
    pub kind: Kind,
}

pub struct Client<R, W> {
    reader: R,
    writer: W,
    hello: Hello,
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

/// Skip what comes before the magic line, such as the banner of a login script.
fn find_magic(r: &mut impl Read) -> io::Result<()> {
    let mut seen = 0;
    let mut window: Vec<u8> = vec![];
    let mut byte = [0u8; 1];
    while seen < 64 << 10 {
        if r.read(&mut byte)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the helper did not start",
            ));
        }
        seen += 1;
        window.push(byte[0]);
        if window.len() > MAGIC.len() {
            window.remove(0);
        }
        if window == MAGIC {
            return Ok(());
        }
    }
    Err(bad("the helper did not start"))
}

impl<R: Read, W: Write> Client<R, W> {
    /// Wait for the helper to start and check its version.
    pub fn new(mut reader: R, writer: W) -> io::Result<Self> {
        find_magic(&mut reader)?;
        let mut c = Client {
            reader,
            writer,
            hello: Hello {
                version: 0,
                root: String::new(),
                os: String::new(),
                arch: String::new(),
            },
        };
        let v = c.call(json!({"op": "hello"}))?;
        let field = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        c.hello = Hello {
            version: v
                .get("version")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad("no version"))?,
            root: field("root").ok_or_else(|| bad("no root"))?,
            os: field("os").unwrap_or_default(),
            arch: field("arch").unwrap_or_default(),
        };
        if c.hello.version != VERSION {
            return Err(io::Error::other(format!(
                "the helper speaks version {}, and the editor speaks version {VERSION}",
                c.hello.version
            )));
        }
        Ok(c)
    }

    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    fn call(&mut self, req: Value) -> io::Result<Value> {
        wire::write_frame(&mut self.writer, &req)?;
        self.answer()
    }

    fn answer(&mut self) -> io::Result<Value> {
        let v = wire::read_frame(&mut self.reader)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "the connection closed"))?;
        match v.get("ok").and_then(Value::as_bool) {
            Some(true) => Ok(v),
            Some(false) => Err(io::Error::other(
                v.get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("the helper failed")
                    .to_string(),
            )),
            None => Err(bad("the answer is wrong")),
        }
    }

    pub fn stat(&mut self, path: &str) -> io::Result<Stat> {
        let v = self.call(json!({"op": "stat", "path": path}))?;
        Ok(Stat {
            kind: Kind::from_name(v.get("kind").and_then(Value::as_str).unwrap_or("")),
            size: v
                .get("size")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad("no size"))?,
            mtime: v
                .get("mtime")
                .and_then(Value::as_u64)
                .ok_or_else(|| bad("no time"))?,
        })
    }

    pub fn list(&mut self, path: &str) -> io::Result<Vec<Entry>> {
        let v = self.call(json!({"op": "list", "path": path}))?;
        let entries = v
            .get("entries")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("no entries"))?;
        entries
            .iter()
            .map(|e| {
                let name = e
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| bad("no name"))?;
                // A name is one part of a path. A helper that sends "a/b" or ".." is wrong.
                if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\0']) {
                    return Err(bad("a name is wrong"));
                }
                Ok(Entry {
                    name: name.to_string(),
                    kind: Kind::from_name(e.get("kind").and_then(Value::as_str).unwrap_or("")),
                })
            })
            .collect()
    }

    /// The bytes of a file, and its time of change. Give the time to [`Client::write`].
    pub fn read(&mut self, path: &str) -> io::Result<(Vec<u8>, u64)> {
        let v = self.call(json!({"op": "read", "path": path}))?;
        let mtime = v
            .get("mtime")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("no time"))?;
        Ok((wire::read_blob(&mut self.reader)?, mtime))
    }

    /// Save a file. With `expected`, the save fails if the file has another time of change. It returns the new time.
    pub fn write(&mut self, path: &str, bytes: &[u8], expected: Option<u64>) -> io::Result<u64> {
        if bytes.len() > wire::MAX_BLOB {
            return Err(io::Error::other("the file is too big"));
        }
        let mut req = json!({"op": "write", "path": path});
        if let Some(m) = expected {
            req["mtime"] = json!(m);
        }
        wire::write_frame(&mut self.writer, &req)?;
        wire::write_blob(&mut self.writer, bytes)?;
        self.answer()?
            .get("mtime")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("no time"))
    }
}
