//! The repo, read through git's own CLI: the only place that builds its
//! command lines.

use crate::cli::refusal;
use crate::documents::Refusal;
use crate::hot::Commit;
use crate::refs::Added;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) -> Result<Vec<u8>, Vec<Refusal>> {
    fed(dir, args, Vec::new(), &[0])
}

/// `git <args>` in `dir`, given `input` on stdin: its stdout, when it exits
/// with one of `ok`.
fn fed(dir: &Path, args: &[&str], input: Vec<u8>, ok: &[i32]) -> Result<Vec<u8>, Vec<Refusal>> {
    let cannot = |e: std::io::Error| {
        vec![refusal(
            &format!("cannot run git: {e}"),
            "install git, on PATH",
        )]
    };
    let mut child = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(cannot)?;
    let mut stdin = child.stdin.take().expect("stdin is piped");
    // Written beside the read, so neither pipe fills while the other waits;
    // a git that stops reading early says so by its exit.
    let writer = std::thread::spawn(move || stdin.write_all(&input));
    let out = child.wait_with_output().map_err(cannot)?;
    let _ = writer.join();
    match out.status.code() {
        Some(code) if ok.contains(&code) => Ok(out.stdout),
        _ => Err(vec![refusal(
            &format!(
                "`git {}` in {} failed: {}",
                args.join(" "),
                dir.display(),
                String::from_utf8_lossy(&out.stderr).trim()
            ),
            "run it in a git repository, or give one with `--repo`",
        )]),
    }
}

/// The paths in git's `-z` output.
fn paths(out: &[u8]) -> Vec<String> {
    out.split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect()
}

/// The top of the repo containing `dir`.
pub(crate) fn top(dir: &Path) -> Result<PathBuf, Vec<Refusal>> {
    let out = git(dir, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(
        String::from_utf8_lossy(&out).trim_end_matches('\n'),
    ))
}

/// Every path git tracks under `top`, from the top, in git's order.
pub(crate) fn tracked(top: &Path) -> Result<Vec<String>, Vec<Refusal>> {
    Ok(paths(&git(top, &["ls-files", "-z"])?))
}

/// The last `n` commits of HEAD's first-parent history, newest first, each
/// with the files it changed against its first parent and those of them it
/// left smaller in bytes; none before the first commit.
pub(crate) fn history(top: &Path, n: usize) -> Result<Vec<Commit>, Vec<Refusal>> {
    if git(top, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        return Ok(Vec::new());
    }
    let n = format!("-n{n}");
    let out = git(
        top,
        &[
            "-c",
            "core.quotePath=false",
            "log",
            "--first-parent",
            "-m",
            "--raw",
            "--format=%x00%h %s",
            &n,
            "HEAD",
        ],
    )?;
    let out = String::from_utf8_lossy(&out);
    // Each commit: its header, and each file it changed with its blob before
    // and after (`:<mode> <mode> <before> <after> <status>\t<path>[\t<to>]`).
    let commits: Vec<_> = out
        .split('\0')
        .filter(|c| !c.is_empty())
        .map(|c| {
            let (header, raw) = c.split_once('\n').unwrap_or((c, ""));
            let files = raw
                .lines()
                .filter_map(|l| {
                    let (meta, paths) = l.strip_prefix(':')?.split_once('\t')?;
                    let mut meta = meta.split(' ').skip(2);
                    let (before, after) = (meta.next()?, meta.next()?);
                    let path = paths.rsplit('\t').next()?;
                    Some((before, after, path.to_string()))
                })
                .collect::<Vec<_>>();
            (header, files)
        })
        .collect();
    let blobs: BTreeSet<&str> = commits
        .iter()
        .flat_map(|(_, files)| files.iter().flat_map(|(b, a, _)| [*b, *a]))
        .collect();
    // `git cat-file` answers a line for each blob in order: its bytes, or
    // that it is missing (a file added or deleted).
    let input: String = blobs.iter().map(|b| format!("{b}\n")).collect();
    let batch = ["cat-file", "--batch-check=%(objectsize)"];
    let out = fed(top, &batch, input.into_bytes(), &[0])?;
    let sizes: BTreeMap<&str, usize> = (blobs.iter())
        .zip(String::from_utf8_lossy(&out).lines())
        .filter_map(|(blob, size)| Some((*blob, size.parse().ok()?)))
        .collect();
    let shrank = |before: &str, after: &str| {
        (sizes.get(before).zip(sizes.get(after))).is_some_and(|(b, a)| a < b)
    };
    Ok(commits
        .into_iter()
        .map(|(header, files)| {
            let (commit, subject) = header.split_once(' ').unwrap_or((header, ""));
            Commit {
                commit: commit.to_string(),
                subject: subject.to_string(),
                shrank: files
                    .iter()
                    .filter(|(before, after, _)| shrank(before, after))
                    .map(|(_, _, path)| path.clone())
                    .collect(),
                files: files.into_iter().map(|(_, _, path)| path).collect(),
            }
        })
        .collect())
}

/// The bytes of each path a commit tracks.
pub(crate) type Sizes = BTreeMap<String, usize>;

/// The commit that last changed `path` (short), `file`'s text at it, and its
/// [`Sizes`]; none before a commit changes `path` or holds `file`.
pub(crate) fn at_last_change(
    top: &Path,
    path: &str,
    file: &str,
) -> Option<(String, String, Sizes)> {
    let commit = git(top, &["log", "-1", "--format=%h", "--", path]).ok()?;
    let commit = String::from_utf8_lossy(&commit).trim().to_string();
    let text = git(top, &["show", &format!("{commit}:{file}")]).ok()?;
    let tree = git(top, &["ls-tree", "-r", "-l", "-z", &commit]).ok()?;
    let sizes = tree.split(|b| *b == 0).filter_map(|e| {
        let e = String::from_utf8_lossy(e);
        let (header, path) = e.split_once('\t')?;
        Some((
            path.to_string(),
            header.split_whitespace().nth(3)?.parse().ok()?,
        ))
    });
    Some((
        commit,
        String::from_utf8_lossy(&text).into_owned(),
        sizes.collect(),
    ))
}

/// Those of `paths`, each from the top, that git's ignore rules match, with
/// no regard to whether git tracks them (`git check-ignore --no-index`):
/// one call for them all.
pub(crate) fn ignored(top: &Path, wanted: &BTreeSet<String>) -> Result<Vec<String>, Vec<Refusal>> {
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let input = wanted.iter().flat_map(|p| p.bytes().chain([0])).collect();
    // It exits 1 when it matches none of them.
    let args = ["check-ignore", "--no-index", "--stdin", "-z"];
    Ok(paths(&fed(top, &args, input, &[0, 1])?))
}

/// Whether `git <args>` in `dir` exits 0.
fn succeeds(dir: &Path, args: &[&str]) -> bool {
    git(dir, args).is_ok()
}

/// The commit the change starts from: HEAD's merge base with its target,
/// the branch it lands on. That is `origin/HEAD` (the remote's default
/// branch), or factorium's `origin/proving` when HEAD forks from it later,
/// as slimfit takes it; `None` with neither, or no HEAD.
fn start(top: &Path) -> Option<String> {
    let base = |target: &str| {
        let out = git(top, &["merge-base", "HEAD", target]).ok()?;
        Some(String::from_utf8_lossy(&out).trim().to_string())
    };
    match (base("origin/HEAD"), base("origin/proving")) {
        (Some(main), Some(proving)) => Some(
            if succeeds(top, &["merge-base", "--is-ancestor", &main, &proving]) {
                proving
            } else {
                main
            },
        ),
        (main, proving) => main.or(proving),
    }
}

/// The lines (from 1) the working tree adds to each of `files` since the
/// change's start (`start`), as `git diff` shows them added; `None` when
/// there is no target, and, without asking git, when `files` is empty.
pub(crate) fn added(top: &Path, files: &[&str]) -> Result<Option<Added>, Vec<Refusal>> {
    let Some(from) = files.first().and_then(|_| start(top)) else {
        return Ok(None);
    };
    let mut added = Added::new();
    for file in files {
        let path = format!(":(literal){file}");
        let args = [
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "-U0",
            &from,
            "--",
            &path,
        ];
        let out = git(top, &args)?;
        let lines = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| hunk(l.strip_prefix("@@ ")?))
            .flatten()
            .collect();
        added.insert(file.to_string(), lines);
    }
    Ok(Some(added))
}

/// The lines a hunk header after its `@@ ` adds: `+<start>[,<count>]`,
/// `count` 1 when not written.
fn hunk(header: &str) -> Option<std::ops::Range<usize>> {
    let new = header.split(' ').find_map(|w| w.strip_prefix('+'))?;
    let (start, count) = new.split_once(',').unwrap_or((new, "1"));
    let start: usize = start.parse().ok()?;
    Some(start..start + count.parse::<usize>().ok()?)
}
