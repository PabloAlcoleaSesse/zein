//! The format of the messages. A frame is a 4 byte length (big endian) and then JSON. A blob is a 4 byte
//! length and then raw bytes: it carries the content of a file. Both ends check the lengths before they
//! allocate, so a wrong or a hostile peer cannot make the other end use all its memory.

use serde_json::Value;
use std::io::{self, Read, Write};

/// The biggest JSON frame.
pub const MAX_FRAME: usize = 1 << 20;
/// The biggest file that moves in one message.
pub const MAX_BLOB: usize = 64 << 20;

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg)
}

pub fn write_frame(w: &mut impl Write, v: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(v)?;
    if bytes.len() > MAX_FRAME {
        return Err(bad("the message is too big"));
    }
    w.write_all(&(bytes.len() as u32).to_be_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

/// Read one frame. `None` means that the other end closed the stream between two frames.
pub fn read_frame(r: &mut impl Read) -> io::Result<Option<Value>> {
    let mut head = [0u8; 4];
    let first = loop {
        match r.read(&mut head[..1]) {
            Ok(n) => break n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    };
    if first == 0 {
        return Ok(None);
    }
    r.read_exact(&mut head[1..])?;
    let len = u32::from_be_bytes(head) as usize;
    if len > MAX_FRAME {
        return Err(bad("the message is too big"));
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body)?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|_| bad("the message is not JSON"))
}

pub fn write_blob(w: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_BLOB {
        return Err(bad("the file is too big"));
    }
    w.write_all(&(bytes.len() as u32).to_be_bytes())?;
    w.write_all(bytes)?;
    w.flush()
}

pub fn read_blob(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut head = [0u8; 4];
    r.read_exact(&mut head)?;
    let len = u32::from_be_bytes(head) as usize;
    if len > MAX_BLOB {
        return Err(bad("the file is too big"));
    }
    // The buffer grows with the bytes that arrive, so a false length costs nothing.
    let mut out = Vec::with_capacity(len.min(1 << 20));
    r.take(len as u64).read_to_end(&mut out)?;
    if out.len() != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(out)
}
