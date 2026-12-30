//! Edit files on another computer over SSH.
//!
//! The editor starts the system `ssh` program. `ssh` encrypts the connection and checks the host key, and it
//! uses the keys of the user. On the other computer `ssh` starts the helper program `zein-agent`. The editor
//! and the helper talk through the pipe of `ssh`: see [`wire`] for the format. This crate never reads a key
//! or a password.

mod agent;
mod client;
mod target;
pub mod wire;

pub use agent::serve;
pub use client::{Client, Entry, Hello, Stat};
pub use target::{Target, shell_quote};

/// The version of the protocol. The editor refuses a helper with another version.
pub const VERSION: u64 = 1;

/// The helper writes this line first. The client skips anything before it, such as the banner of a login script.
pub const MAGIC: &[u8] = b"zein-agent/1\n";

/// The kind of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    File,
    Dir,
    Link,
    Other,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Dir => "dir",
            Kind::Link => "link",
            Kind::Other => "other",
        }
    }

    pub(crate) fn from_name(s: &str) -> Kind {
        match s {
            "file" => Kind::File,
            "dir" => Kind::Dir,
            "link" => Kind::Link,
            _ => Kind::Other,
        }
    }
}
