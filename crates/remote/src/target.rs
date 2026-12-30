//! The name of a remote project: `user@host:/path`. The text comes from the user, and later it goes to the
//! `ssh` program and to a shell. So the parser accepts only plain names. A host that starts with `-` would
//! be an option of `ssh` (`-oProxyCommand=...` runs a program).

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub user: Option<String>,
    pub host: String,
    /// An absolute path, or one that starts with `~/`.
    pub path: String,
}

fn name_ok(s: &str, extra: &[char]) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && s.chars().all(|c| {
            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') || extra.contains(&c)
        })
}

impl Target {
    pub fn parse(text: &str) -> Result<Target, String> {
        let err = |why: &str| format!("\"{}\" is not a remote project: {why}", text.escape_debug());
        let (left, path) = if let Some(rest) = text
            .strip_prefix('[')
            .or_else(|| text.split_once("@[").map(|(_, r)| r))
        {
            // A host in brackets (an IPv6 address): the user part is cut off below.
            let end = rest
                .find(']')
                .ok_or_else(|| err("a bracket is not closed"))?;
            let after = rest[end + 1..]
                .strip_prefix(':')
                .ok_or_else(|| err("use user@host:/path"))?;
            let cut = text.len() - rest.len() + end + 1;
            (&text[..cut], after)
        } else {
            text.split_once(':')
                .ok_or_else(|| err("use user@host:/path"))?
        };
        let (user, host) = match left.split_once('@') {
            Some((u, h)) => (Some(u), h),
            None => (None, left),
        };
        let host = host
            .strip_prefix('[')
            .and_then(|h| h.strip_suffix(']'))
            .map_or_else(
                || {
                    if name_ok(host, &[]) {
                        Ok(host)
                    } else {
                        Err(err("the host name has a wrong character"))
                    }
                },
                |h| {
                    if name_ok(h, &[':']) {
                        Ok(h)
                    } else {
                        Err(err("the address has a wrong character"))
                    }
                },
            )?;
        if let Some(u) = user
            && !name_ok(u, &[])
        {
            return Err(err("the user name has a wrong character"));
        }
        let path_ok = path == "~" || path.starts_with("~/") || path.starts_with('/');
        if !path_ok || path.chars().any(char::is_control) {
            return Err(err(
                "the path must start with / or ~/ and have no control character",
            ));
        }
        Ok(Target {
            user: user.map(str::to_string),
            host: host.to_string(),
            path: path.to_string(),
        })
    }

    /// The arguments for `ssh`. `agent` is the command that starts the helper on the other computer. It is
    /// shell text that the editor wrote, not text of the user.
    pub fn ssh_args(&self, agent: &str) -> Vec<String> {
        let who = match &self.user {
            Some(u) => format!("{u}@{}", self.host),
            None => self.host.clone(),
        };
        let root = match self.path.as_str() {
            "~" => "\"$HOME\"".to_string(),
            p => match p.strip_prefix("~/") {
                Some(rest) => format!("\"$HOME\"/{}", shell_quote(rest)),
                None => shell_quote(p),
            },
        };
        let mut args: Vec<String> = [
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ClearAllForwardings=yes",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "--",
        ]
        .map(String::from)
        .into();
        args.push(who);
        args.push(format!("{agent} --root {root}"));
        args
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(u) = &self.user {
            write!(f, "{u}@")?;
        }
        if self.host.contains(':') {
            write!(f, "[{}]", self.host)?;
        } else {
            write!(f, "{}", self.host)?;
        }
        write!(f, ":{}", self.path)
    }
}

/// Make `s` one word for a POSIX shell.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}
