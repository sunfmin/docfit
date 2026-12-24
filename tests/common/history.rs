//! A repo with a history, made by one git process however many its commits:
//! declared by the tests that need one.

use crate::common::{git, isolated};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// A git repo in a temp dir of the commits and refs `stream` gives
/// (`git fast-import`), with its branch `branch` checked out.
pub fn imported(stream: &str, branch: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q"]);
    import(dir.path(), stream);
    git(dir.path(), &["checkout", "-q", "-f", branch]);
    dir
}

fn import(dir: &Path, stream: &str) {
    let mut import = isolated(Command::new("git"), dir)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = import.stdin.take().unwrap();
    stdin.write_all(stream.as_bytes()).unwrap();
    drop(stdin);
    assert!(import.wait().unwrap().success());
}
