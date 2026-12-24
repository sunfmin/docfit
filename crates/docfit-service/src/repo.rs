//! The repo, read through git's own CLI: the only place that builds its
//! command lines.

use crate::documents::Refusal;
use crate::hot::Commit;
use crate::refusal;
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
    fed_under(&[], dir, args, input, ok)
}

/// [`fed`], with `env` added to git's environment.
fn fed_under(
    env: &[(&str, &str)],
    dir: &Path,
    args: &[&str],
    input: Vec<u8>,
    ok: &[i32],
) -> Result<Vec<u8>, Vec<Refusal>> {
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
        .envs(env.iter().copied())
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

/// The Markdown paths at the tip of each local branch and remote-tracking
/// ref, but not of the branch checked out, whose files are the tree's own. It
/// reads what the repo holds, with no network, and passes over what it cannot
/// read.
pub(crate) struct Tips {
    /// Each ref's full name, with the tree at its tip.
    refs: Vec<(String, String)>,
    /// Each such tree's Markdown paths: many tips share a tree.
    trees: BTreeMap<String, Vec<String>>,
}

/// The other branches that added a path, by their short names.
pub(crate) struct Adding {
    pub(crate) branches: Vec<String>,
    /// Whether they are the change's targets: the path has landed.
    pub(crate) landed: bool,
}

impl Tips {
    pub(crate) fn read(top: &Path) -> Tips {
        // `%(HEAD)` is `*` on the branch checked out, a space on any other; a
        // symbolic ref (`origin/HEAD`) is another ref's second name.
        let format = "--format=%(HEAD)%(symref) %(objectname)^{tree} %(refname)";
        let refs = git(top, &["for-each-ref", format, "refs/heads", "refs/remotes"]);
        let tips: Vec<String> = String::from_utf8_lossy(&refs.unwrap_or_default())
            .lines()
            .filter_map(|l| Some(l.strip_prefix("  ")?.to_string()))
            .collect();
        let batch = ["cat-file", "--batch-check=%(objectname) %(rest)"];
        // A tip that is gone is answered `<id>^{tree} missing`.
        let refs: Vec<(String, String)> = (offline(top, &batch, &tips).lines())
            .filter_map(|l| l.split_once(' '))
            .filter(|(tree, _)| !tree.contains('^'))
            .map(|(tree, name)| (name.to_string(), tree.to_string()))
            .collect();
        // Each tree against the empty one: every path in it, in one call for all.
        let empty = git(top, &["hash-object", "-t", "tree", "--stdin"]).unwrap_or_default();
        let empty = format!("{} ", String::from_utf8_lossy(&empty).trim());
        let distinct: BTreeSet<&String> = refs.iter().map(|(_, tree)| tree).collect();
        let pairs: Vec<String> = distinct.iter().map(|t| format!("{empty}{t}")).collect();
        let list = "diff-tree --stdin -r -z --name-only --no-renames --no-commit-id -- *.md";
        let list: Vec<&str> = list.split(' ').collect();
        let mut trees: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut tree = String::new();
        for path in paths(offline(top, &list, &pairs).as_bytes()) {
            // Git writes each pair, then a newline, before the pair's paths.
            let mut path = path.as_str();
            while let Some((pair, rest)) = path.split_once('\n')
                && pairs.iter().any(|p| p == pair)
            {
                (tree, path) = (pair[empty.len()..].to_string(), rest);
            }
            if !path.is_empty() {
                trees
                    .entry(tree.clone())
                    .or_default()
                    .push(path.to_string());
            }
        }
        Tips { refs, trees }
    }

    /// Every path at any of the tips, once.
    pub(crate) fn paths(&self) -> Vec<String> {
        let all: BTreeSet<&String> = self.trees.values().flatten().collect();
        all.into_iter().cloned().collect()
    }

    /// The branches that added `theirs` while the change checked out added
    /// `mine`; none when it did not. Once `theirs` is on a target, only the
    /// targets that added it since HEAD forked from them.
    pub(crate) fn adding(&self, top: &Path, theirs: &str, mine: &str) -> Adding {
        let targets: Vec<String> = (TARGETS.iter())
            .filter_map(|t| line(top, &["rev-parse", "--symbolic-full-name", t]))
            .collect();
        let (on_targets, others): (Vec<&str>, Vec<&str>) = (self.refs.iter())
            .filter(|(_, tree)| {
                (self.trees.get(tree)).is_some_and(|paths| paths.iter().any(|p| p == theirs))
            })
            .map(|(name, _)| name.as_str())
            .partition(|name| targets.iter().any(|t| t == name));
        let landed = !on_targets.is_empty();
        // What a branch merged into HEAD or a target holds is at their merge
        // base, so it added nothing.
        let mut from = vec!["HEAD"];
        if !landed {
            from.extend(targets.iter().map(String::as_str));
        }
        let start = start(top);
        let branches = if landed { on_targets } else { others };
        let branches = (branches.into_iter())
            .filter(|branch| {
                let forks = from.iter().filter_map(|f| merge_base(top, f, branch));
                let forks: Vec<String> = forks.collect();
                // With no target, the change starts where the two forked.
                let start = start.as_ref().or(forks.first());
                !start.is_some_and(|s| holds(top, s, mine))
                    && !forks.iter().any(|f| holds(top, f, theirs))
            })
            // `x` of `refs/heads/x`, `origin/x` of `refs/remotes/origin/x`.
            .filter_map(|name| Some(name.splitn(3, '/').nth(2)?.to_string()))
            .collect();
        Adding { branches, landed }
    }
}

/// Whether `commit` holds a file at `path`, fetching nothing.
fn holds(top: &Path, commit: &str, path: &str) -> bool {
    let env = [("GIT_NO_LAZY_FETCH", "1")];
    let args = ["ls-tree", "--name-only", commit, "--", path];
    fed_under(&env, top, &args, Vec::new(), &[0]).is_ok_and(|out| !out.is_empty())
}

/// The one line `git <args>` answers; `None` when it fails or answers none.
fn line(top: &Path, args: &[&str]) -> Option<String> {
    let out = git(top, args).ok()?;
    let line = String::from_utf8_lossy(&out).trim().to_string();
    (!line.is_empty()).then_some(line)
}

fn merge_base(top: &Path, a: &str, b: &str) -> Option<String> {
    line(top, &["merge-base", a, b])
}

/// What `git <args>` answers on `lines`, fed on stdin, fetching nothing a
/// partial clone lacks. Git stops at a line it cannot read: the lines are then
/// halved, down to that one, which is passed over.
fn offline(top: &Path, args: &[&str], lines: &[String]) -> String {
    let input = lines.iter().flat_map(|l| l.bytes().chain(*b"\n"));
    let env = [("GIT_NO_LAZY_FETCH", "1")];
    match fed_under(&env, top, args, input.collect(), &[0]) {
        Ok(out) => String::from_utf8_lossy(&out).into_owned(),
        Err(_) if lines.len() < 2 => String::new(),
        Err(_) => {
            let (a, b) = lines.split_at(lines.len() / 2);
            offline(top, args, a) + &offline(top, args, b)
        }
    }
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

/// The branches a change may land on (`start`).
const TARGETS: [&str; 2] = ["origin/HEAD", "origin/proving"];

/// The commit the change starts from: HEAD's merge base with its target,
/// the branch it lands on. That is `origin/HEAD` (the remote's default
/// branch), or factorium's `origin/proving` when HEAD forks from it later,
/// as slimfit takes it; `None` with neither, or no HEAD.
fn start(top: &Path) -> Option<String> {
    match TARGETS.map(|target| merge_base(top, "HEAD", target)).into() {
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

/// The lines (from 1) the working tree adds to a file since the change's
/// start (`start`, found on the first file asked of, once), as `git diff`
/// shows them added; `None` with no target, or when git cannot say.
pub(crate) fn added(top: &Path) -> impl FnMut(&str) -> Option<BTreeSet<usize>> {
    let mut from = None;
    move |file| {
        let from = from.get_or_insert_with(|| start(top)).as_deref()?;
        let path = format!(":(literal){file}");
        let args = [
            "diff",
            "--no-ext-diff",
            "--no-renames",
            "-U0",
            from,
            "--",
            &path,
        ];
        let out = git(top, &args).ok()?;
        let lines = String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|l| hunk(l.strip_prefix("@@ ")?))
            .flatten()
            .collect();
        Some(lines)
    }
}

/// The lines a hunk header after its `@@ ` adds: `+<start>[,<count>]`,
/// `count` 1 when not written.
fn hunk(header: &str) -> Option<std::ops::Range<usize>> {
    let new = header.split(' ').find_map(|w| w.strip_prefix('+'))?;
    let (start, count) = new.split_once(',').unwrap_or((new, "1"));
    let start: usize = start.parse().ok()?;
    Some(start..start + count.parse::<usize>().ok()?)
}
