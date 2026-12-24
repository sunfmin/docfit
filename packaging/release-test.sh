#!/bin/sh
# Checks `release.sh cut` without building or publishing (gate.sh runs it):
# cargo, rustup, lipo, codesign, curl and gh are faked, origin is a bare repo
# here. A run unfinished when the cut ends is cancelled before its tag goes; a
# run that completed, or was there before the dispatch, never is; a run with a
# job GitHub never gave a runner, and none that ran and failed, is run again,
# and no other red one; a cut that lacked only a runner at its limit exits 75, any
# other that fails 1; a failing gh poll is tried again; what the tap published is checked; a tag the cut pushed
# is gone from origin when it ends, and one origin already had on HEAD stays.
# Its two parts, as factorium.toml's [cut] runs them: prepare builds and tags
# nothing, publish builds nothing and takes only what prepare left; TERM leaves
# a run that goes on or is green with its tag, else takes the tag away.
# The formula's desc is Cargo.toml's description, and a bad one is refused
# before anything is built; the formula is marked an agent's tool, with when
# to reach for it (the skill's description), exactly when the repo holds its
# skill, and a skill whose description does not begin `Use when` is refused.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
mkdir -p "$t/bin" "$t/repo/packaging" "$t/repo/skills/docfit" "$t/tap"
cp "$here/release.sh" "$t/repo/packaging/"
good_desc="Keeps each of a repo's documents in its one home and within its size budget"
printf '[package]\nname = "docfit"\ndescription = "%s"\n' "$good_desc" >"$t/repo/Cargo.toml"
good_when="Use when a task asks to keep a repo's documents in their homes"
printf -- '---\nname: docfit\ndescription: %s\n---\n\n# docfit\n' "$good_when" >"$t/repo/skills/docfit/SKILL.md"
cat >"$t/bin/cargo" <<'EOF'
#!/bin/sh
prev=
for a; do case "$prev" in --target) target=$a ;; esac; prev=$a; done
mkdir -p "target/$target/release"
printf '#!/bin/sh\necho "docfit %s"\n' "$DOCFIT_RELEASE" >"target/$target/release/docfit"
chmod +x "target/$target/release/docfit"
EOF
cat >"$t/bin/rustup" <<'EOF'
#!/bin/sh
[ "$1" != which ] || echo "$(dirname "$0")/cargo"
EOF
cat >"$t/bin/lipo" <<'EOF'
#!/bin/sh
case "$1" in -archs) echo "x86_64 arm64" ;; -create) cp "$4" "$3" ;; esac
EOF
# codesign: the signature of what the tap published is by $AUTHORITY.
cat >"$t/bin/codesign" <<'EOF'
#!/bin/sh
case "$1" in -dv) printf 'Authority=%s\nTeamIdentifier=ABCDE12345\n' "$AUTHORITY" >&2 ;; esac
EOF
# curl: any url is the archive the tap published.
cat >"$t/bin/curl" <<'EOF'
#!/bin/sh
prev=
for a; do case "$prev" in -o) out=$a ;; esac; prev=$a; done
cp "$FAKE/tap/docfit.tar.gz" "$out"
[ "${TERM_IN:-}" != curl ] || { kill -TERM "$PPID"; exit 143; }
EOF
# The clock is $FAKE/clock: `sleep` moves it, `date +%s` reads it.
# $TERM_IN names the stand-in in which TERM comes, curl, sleep or gh (as it is
# asked for a run, which GitHub then never has): factorium sends it to every
# process of the cut, so to the stand-in and the script both.
cat >"$t/bin/sleep" <<'EOF'
#!/bin/sh
echo $(($(cat "$FAKE/clock") + $1)) >"$FAKE/clock"
[ "${TERM_IN:-}" != sleep ] || { kill -TERM "$PPID"; exit 143; }
EOF
cat >"$t/bin/date" <<'EOF'
#!/bin/sh
cat "$FAKE/clock"
EOF
# gh: `workflow run` makes run <n+1>, unless $NO_RUN is set, and fails though
# it made it when $UNANSWERED is; `run view` reports
# it as $RUN_ENDS, its jobs being $JOBS; but the cut's first $LOST runs
# end in failure, their jobs being $LOST_JOBS. After a dispatch,
# `run list`, `run view` and the read of a run's jobs first fail as many times
# as $FAKE/fail-list, fail-view and fail-jobs say; `gh api` prints the error's
# body on stdout then, --jq not applied. `run cancel` is logged with whether
# origin still had the tag then.
cat >"$t/bin/gh" <<'EOF'
#!/bin/sh
flaky() {
    f=$(cat "$FAKE/fail-$1" 2>/dev/null || echo 0)
    [ "$f" -gt 0 ] || return 0
    echo $((f - 1)) >"$FAKE/fail-$1"
    [ "$1" != jobs ] || echo '{"message":"Server Error","status":"500"}'
    echo "HTTP 500: Internal Server Error" >&2
    exit 1
}
lost() { [ "$(grep -c '^workflow run' "$FAKE/calls")" -le "$LOST" ]; }
# answer <json>: as gh prints it through the --jq given last.
answer() { echo "$1" | jq -r "$jq"; }
for jq; do :; done
case "$1 $2" in
"workflow run")
    echo "$*" >>"$FAKE/calls"
    [ "${TERM_IN:-}" != gh ] || { kill -TERM "$PPID"; exit 143; }
    [ -n "$NO_RUN" ] || echo $(($(cat "$FAKE/n") + 1)) >"$FAKE/n"
    [ -z "${UNANSWERED:-}" ] || { echo "HTTP 502: Bad Gateway" >&2; exit 1; }
    ;;
"run list")
    [ ! -s "$FAKE/calls" ] || flaky list
    n=$(cat "$FAKE/n")
    [ "$n" = 0 ] || echo "$n"
    ;;
"run view")
    case "$*" in *--log-failed*) echo "the run's failed log"; exit 0 ;; esac
    flaky view
    if lost; then echo "completed failure"; else echo "$RUN_ENDS"; fi
    ;;
"api repos/sunfmin/homebrew-tap/actions/runs/$(cat "$FAKE/n")/jobs")
    flaky jobs
    if lost; then JOBS=$LOST_JOBS; fi
    answer "{\"jobs\": [$JOBS]}"
    ;;
"api repos/sunfmin/homebrew-tap/check-runs/90/annotations")
    answer '[{"annotation_level": "failure", "message": "The job was not acquired by Runner"}]'
    ;;
"api repos/sunfmin/homebrew-tap/check-runs/91/annotations")
    answer '[{"annotation_level": "failure", "message": "Process completed with exit code 1."}]'
    ;;
"api repos/sunfmin/homebrew-tap/check-runs/9"[23]"/annotations") answer '[]' ;;
"run cancel")
    there=$(git ls-remote "$FAKE/origin.git" refs/tags/v1.2.3)
    echo "run cancel $3 tag:${there:+there}" >>"$FAKE/calls"
    ;;
"api repos/sunfmin/homebrew-tap/contents/Formula/docfit.rb") cat "$FAKE/tap/docfit.rb" ;;
*) echo "gh: no stand-in for: $*" >&2; exit 1 ;;
esac
EOF
chmod +x "$t/bin/"*
git init -q --bare "$t/origin.git"
cd "$t/repo"
git init -q && git config user.email t@t && git config user.name t
git add . && git commit -q -m one
git remote add origin "$t/origin.git"
echo 0 >"$t/n"
echo 1000 >"$t/clock"
# A run's job as GitHub's API says it: one never given a runner, one that ran
# and failed, one that ran green, and one skipped.
UNSTARTED='{"id": 90, "conclusion": "cancelled", "runner_id": 0, "steps": []}'
RAN='{"id": 91, "conclusion": "failure", "runner_id": 7, "steps": [{"name": "Build"}]}'
GREEN='{"id": 92, "conclusion": "success", "runner_id": 7, "steps": [{"name": "Test"}]}'
SKIPPED='{"id": 93, "conclusion": "skipped", "runner_id": null, "steps": []}'
# A job of a run that goes on: one waiting for a runner, and one that has its.
WAITING='{"id": 94, "conclusion": null, "runner_id": 0, "steps": []}'
GOING='{"id": 95, "conclusion": null, "runner_id": 7, "steps": [{"name": "Build"}]}'
# A job cancelled while it ran.
STOPPED='{"id": 96, "conclusion": "cancelled", "runner_id": 7, "steps": [{"name": "Build"}]}'

# publish <version> [sha256]: the tap's formula at <version>, naming its
# archive at its own sha256 or the one given.
printf 'the signed binary\n' >"$t/tap/docfit"
tar -czf "$t/tap/docfit.tar.gz" -C "$t/tap" docfit
publish() {
    cat >"$t/tap/docfit.rb" <<EOF
class Docfit < Formula
  url "https://example.invalid/docfit.tar.gz"
  sha256 "${2:-$(shasum -a 256 "$t/tap/docfit.tar.gz" | cut -d' ' -f1)}"
  version "$1"
end
EOF
}
# run_mode <mode> <how the run ends>: `release.sh <mode>` of v1.2.3, its gh
# calls in $t/calls. Set LIMIT, NO_RUN, LOST, LOST_JOBS, JOBS, AUTHORITY, UNANSWERED or TERM_IN for it
# in a subshell: sh keeps a variable set before a function call.
run_mode() {
    : >"$t/calls"
    env PATH="$t/bin:$PATH" FAKE="$t" RUN_ENDS="$2" NO_RUN="${NO_RUN:-}" \
        LOST="${LOST:-0}" LOST_JOBS="${LOST_JOBS:-$UNSTARTED}" JOBS="${JOBS-$RAN}" \
        AUTHORITY="${AUTHORITY:-Developer ID Application: T (ABCDE12345)}" \
        TERM_IN="${TERM_IN:-}" UNANSWERED="${UNANSWERED:-}" RELEASE_POLL=1 RELEASE_WAIT_LIMIT="${LIMIT:-20}" \
        packaging/release.sh "$1" v1.2.3 >"$t/out" 2>&1
}
run_cut() { run_mode cut "$1"; }
fail() { echo "release-test: $*" >&2; cat "$t/calls" "$t/out" >&2; exit 1; }
says() { grep -qF -- "$1" "$t/out" || fail "the cut does not say: $1"; }
# exits <code> <how the run ends>: the cut ends with that exit code: 75 tells
# factorium the release host had no room, and to cut again by itself; 1, that
# something is wrong.
exits() {
    got=0
    run_cut "$2" || got=$?
    [ "$got" = "$1" ] || fail "the cut exited $got, not $1"
}
dispatched() {
    n=$(grep -c '^workflow run' "$t/calls") || true
    [ "$n" = "$1" ] || fail "the cut ran the tap's workflow $n times, not $1"
}
tagged() { git ls-remote "$t/origin.git" refs/tags/v1.2.3 | cut -f1; }
untagged() { [ -z "$(tagged)" ] || fail "the tag the cut pushed is still on origin"; }
uncancelled() { ! grep "^run cancel" "$t/calls" || fail "the cut cancelled a run it must not"; }

# The run completes: nothing is cancelled, and the tag goes.
publish 1.2.3
run_cut "completed success" || fail "a run that succeeds fails the cut"
grep -qx "workflow run release.yml -R sunfmin/homebrew-tap -f repo=docfit -f tag=v1.2.3" "$t/calls" ||
    fail "the cut did not run the tap's workflow"
uncancelled
untagged
[ -z "$(git tag)" ] || fail "the cut left a tag here: factorium's own tag step would fail"

exits 1 "completed failure"
says "the run's failed log"
says "failure: Process completed with exit code 1."
dispatched 1
uncancelled
untagged

# GitHub gives the first two runs no runner: each is run again, saying why.
echo 1 >"$t/fail-jobs"
(LOST=2 run_cut "completed success") || fail "runs never given a runner fail the cut"
[ "$(cat "$t/fail-jobs")" = 0 ] || fail "gh was not asked for the jobs again"
says "failure: The job was not acquired by Runner"
dispatched 3
uncancelled
untagged

# So is a run whose macOS job alone had no runner, beside jobs that ran green
# or were skipped.
(LOST=1 LOST_JOBS="$GREEN, $SKIPPED, $UNSTARTED" run_cut "completed success") ||
    fail "a run whose macOS job alone had no runner fails the cut"
says "failure: The job was not acquired by Runner"
dispatched 2
uncancelled
untagged

# A run with a job that ran and failed is not run again, whatever another job
# lacked; nor is one none of whose jobs waited for a runner.
for jobs in "$RAN, $SKIPPED, $UNSTARTED" "$SKIPPED"; do
    (LOST=1 LOST_JOBS=$jobs exits 1 "completed success")
    dispatched 1
    uncancelled
    untagged
done

# A run cancelled in the queue was stopped by someone, and one without a job
# is a broken workflow: neither is run again.
(JOBS=$UNSTARTED exits 1 "completed cancelled")
dispatched 1
untagged
(JOBS='' exits 1 "completed failure")
dispatched 1
untagged

# The last run decides: one that ran and failed, or was cancelled, after a lost
# one is no want of a runner.
(LOST=1 exits 1 "completed failure")
dispatched 2
untagged
(LOST=1 JOBS=$UNSTARTED exits 1 "completed cancelled")
dispatched 2
untagged

# The limit passes after a lost run: the one run again is cancelled, then the
# tag goes. A lost run that ends at the limit is not run again.
(LOST=1 LIMIT=5 JOBS=$WAITING exits 75 "queued ")
says "GitHub gave no runner to run $(($(cat "$t/n") - 1))"
dispatched 2
[ "$(grep "^run cancel" "$t/calls")" = "run cancel $(cat "$t/n") tag:there" ] ||
    fail "the run again was not the one cancelled before the tag went"
untagged
(LOST=1 LIMIT=0 exits 75 "completed success")
says "GitHub gave no runner to run $(cat "$t/n")"
dispatched 1
uncancelled
untagged

# The limit passes with the run queued: it is cancelled, then the tag goes.
cancelled() {
    grep -qx "run cancel $(cat "$t/n") tag:there" "$t/calls" || fail "the run was not cancelled before the tag went"
    untagged
}
(LIMIT=0 JOBS="$SKIPPED, $WAITING" exits 75 "queued ")
says "still 'queued '"
says "GitHub gave a job of run $(cat "$t/n") no runner"
cancelled

# So it is beside a job that ran green.
(LIMIT=0 JOBS="$GREEN, $WAITING" exits 75 "in_progress ")
says "GitHub gave a job of run $(cat "$t/n") no runner"
cancelled

# The limit up on a run a job of which failed, or has its runner and goes on,
# that waits for an approval or another run, or whose jobs cannot be read, is
# no want of one.
for jobs in "$GOING" "$GOING, $WAITING" "$RAN, $WAITING"; do
    (LIMIT=0 JOBS=$jobs exits 1 "in_progress ")
    cancelled
done
for state in "waiting " "pending "; do
    (LIMIT=0 JOBS=$WAITING exits 1 "$state")
    cancelled
done
echo 5 >"$t/fail-jobs"
(LIMIT=0 JOBS=$WAITING exits 1 "queued ")
[ "$(cat "$t/fail-jobs")" = 0 ] || fail "gh was not asked for the jobs 5 times"
cancelled

# After a lost run, which took the time this one needed, a run that goes on is
# want of a runner too, unless a job of it failed or was cancelled, it waits
# for someone, or it has no job to read.
for jobs in "$GOING" "$GREEN, $GOING, $WAITING"; do
    (LOST=1 LIMIT=5 JOBS=$jobs exits 75 "in_progress ")
    says "run $(cat "$t/n") had too little of the limit left"
    dispatched 2
    cancelled
done
for jobs in "$RAN, $GOING" "$RAN, $WAITING" "$STOPPED, $GOING" ""; do
    (LOST=1 LIMIT=5 JOBS=$jobs exits 1 "in_progress ")
    dispatched 2
    cancelled
done
(LOST=1 LIMIT=5 JOBS=$WAITING exits 1 "waiting ")
cancelled

# The dispatched run never shows: the newest before it is not this cut's.
(NO_RUN=yes LIMIT=0 exits 1 "queued ")
says "no release.yml run of docfit v1.2.3"
uncancelled
untagged

# The dispatch fails, but GitHub made the run: it is cancelled all the same.
(UNANSWERED=yes exits 1 "queued ")
cancelled

# A failing poll is no verdict on the run: gh is asked again.
echo 1 >"$t/fail-list"
echo 2 >"$t/fail-view"
run_cut "completed success" || fail "failing gh polls fail the cut"
[ "$(cat "$t/fail-list") $(cat "$t/fail-view")" = "0 0" ] || fail "gh was not asked again"
uncancelled

# What the tap published is not this version, not its sha256, or not signed.
publish 1.2.2
if run_cut "completed success"; then fail "a formula at another version passes the cut"; fi
says "is not docfit 1.2.3"
uncancelled
untagged
publish 1.2.3 "$(printf '%064d' 0)"
if run_cut "completed success"; then fail "an archive at another sha256 passes the cut"; fi
says "is not at the sha256"
uncancelled
untagged
publish 1.2.3
if (AUTHORITY="Apple Development: T" run_cut "completed success"); then fail "another signature passes the cut"; fi
says "not a universal binary signed with Developer ID Application"
uncancelled
untagged

# prepare, [cut]'s step, builds, and neither tags nor runs the tap's workflow.
rm -rf dist
run_mode prepare "completed success" || fail "prepare fails"
[ -x dist/docfit ] || fail "prepare built nothing"
dispatched 0
untagged

# publish, its wait, builds nothing, and its limit counts from its own start,
# however long ago prepare's was.
rm -rf dist
echo 9000 >"$t/clock"
run_mode publish "completed success" || fail "publish fails after prepare"
[ ! -e dist ] || fail "publish built"
dispatched 1
uncancelled
untagged

# terminated <how the run ends>: TERM ends a publish, which cancels nothing:
# there is no time to.
terminated() {
    if run_mode publish "$1"; then fail "publish passes though TERM ended it"; fi
    dispatched 1
    uncancelled
}
# left: TERM left the run's tag on origin, and the publish said so; it is
# taken away for what comes next.
left() {
    [ -n "$(tagged)" ] || fail "TERM took away the tag of a run that goes on or is green"
    says "docfit v1.2.3 is left to its run, with its tag: https://github.com/sunfmin/homebrew-tap/actions/runs/$(cat "$t/n")"
    git push -q origin :refs/tags/v1.2.3
}
(TERM_IN=sleep terminated "in_progress ")
left
(TERM_IN=curl terminated "completed success")
left
# After a run never given a runner, or before the first is there, nothing
# would ever publish the tag.
(LOST=1 TERM_IN=sleep terminated "completed success")
untagged
(TERM_IN=gh terminated "completed success")
untagged

# publish takes only what prepare left at this commit.
git commit -q --allow-empty -m later
if run_mode publish "completed success"; then fail "publish passes at a commit not prepared"; fi
says "packaging/release.sh prepare v1.2.3"
dispatched 0
untagged

# A tag origin has on HEAD is not the cut's to take away; one on another
# commit fails it before the tap's workflow runs.
git push -q origin HEAD:refs/tags/v1.2.3
run_cut "completed success" || fail "a tag origin has on HEAD fails the cut"
[ -n "$(tagged)" ] || fail "the cut took away a tag it did not push"
git commit -q --allow-empty -m two
if run_cut "completed success"; then fail "a tag origin has on another commit passes the cut"; fi
says "not HEAD"
[ ! -s "$t/calls" ] || fail "the cut ran the tap's workflow on another commit's tag"
[ -n "$(tagged)" ] || fail "the cut took away a tag it did not push"
# The formula: Cargo.toml's desc, marked an agent's tool while the skill is there.
build() { env PATH="$t/bin:$PATH" packaging/release.sh build v1.2.3 "$t/built" >"$t/out" 2>&1; }
build || fail "build fails"
grep -qxF "  desc \"$good_desc\"" "$t/built/docfit.rb" || fail "the formula's desc is not Cargo.toml's"
[ "$(sed -n 1,3p "$t/built/docfit.rb")" = "class Docfit < Formula
  # audience: agent
  # agent-when: $good_when" ] || fail "the formula's class does not open marked an agent's tool, with the skill's description"
mv skills skills.away
build || fail "build without the skill fails"
mv skills.away skills
! grep -q 'audience' "$t/built/docfit.rb" || fail "a formula without the skill is marked an agent's tool"
# A bad desc: the dry run refuses it, saying why, before it builds.
cp Cargo.toml Cargo.toml.good
printf '[package]\nname = "docfit"\ndescription = "The x binary: parses a command"\n' >Cargo.toml
: >"$t/calls"
if env PATH="$t/bin:$PATH" DIST="$t/dry" packaging/release.sh dry >"$t/out" 2>&1; then fail "the dry run takes a bad desc"; fi
says "says 'binary' or 'parses a command'"
[ ! -e "$t/dry" ] || fail "the dry run built with a bad desc"
mv Cargo.toml.good Cargo.toml
# A skill that does not say when to reach for the tool: refused before it builds.
cp skills/docfit/SKILL.md SKILL.md.good
printf -- '---\nname: docfit\ndescription: Keeps documents\n---\n' >skills/docfit/SKILL.md
if env PATH="$t/bin:$PATH" DIST="$t/dry" packaging/release.sh dry >"$t/out" 2>&1; then fail "the dry run takes a skill not saying when to use it"; fi
says "does not begin with \`Use when\`"
[ ! -e "$t/dry" ] || fail "the dry run built with a skill not saying when to use it"
mv SKILL.md.good skills/docfit/SKILL.md
echo "release-test: ok"
