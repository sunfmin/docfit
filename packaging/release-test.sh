#!/bin/sh
# Checks `release.sh cut` without building or publishing (gate.sh runs it):
# cargo, rustup, lipo, codesign, curl and gh are faked, origin is a bare repo
# here. A run unfinished when the cut ends is cancelled before its tag goes; a
# run that completed, or was there before the dispatch, never is; a failing gh
# poll is tried again; what the tap published is checked; a tag the cut pushed
# is gone from origin when it ends, and one origin already had on HEAD stays.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
mkdir -p "$t/bin" "$t/repo/packaging" "$t/tap"
cp "$here/release.sh" "$t/repo/packaging/"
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
EOF
# gh: `workflow run` makes run <n+1>, unless $NO_RUN is set, which `run view`
# reports as $RUN_ENDS. After a dispatch, `run list` and `run view` first fail
# as many times as $FAKE/fail-list and $FAKE/fail-view say. `run cancel` is
# logged with whether origin still had the tag then.
cat >"$t/bin/gh" <<'EOF'
#!/bin/sh
flaky() {
    f=$(cat "$FAKE/fail-$1" 2>/dev/null || echo 0)
    [ "$f" -gt 0 ] || return 0
    echo $((f - 1)) >"$FAKE/fail-$1"
    echo "HTTP 500: Internal Server Error" >&2
    exit 1
}
case "$1 $2" in
"workflow run")
    echo "$*" >>"$FAKE/calls"
    [ -n "$NO_RUN" ] || echo $(($(cat "$FAKE/n") + 1)) >"$FAKE/n"
    ;;
"run list")
    [ ! -s "$FAKE/calls" ] || flaky list
    n=$(cat "$FAKE/n")
    [ "$n" = 0 ] || echo "$n"
    ;;
"run view")
    case "$*" in *--log-failed*) echo "the run's failed log"; exit 0 ;; esac
    flaky view
    echo "$RUN_ENDS"
    ;;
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
# run_cut <how the run ends>: the cut of v1.2.3, its gh calls in $t/calls.
# Set LIMIT, NO_RUN or AUTHORITY for it in a subshell: sh keeps a variable set
# before a function call.
run_cut() {
    : >"$t/calls"
    env PATH="$t/bin:$PATH" FAKE="$t" RUN_ENDS="$1" NO_RUN="${NO_RUN:-}" \
        AUTHORITY="${AUTHORITY:-Developer ID Application: T (ABCDE12345)}" \
        RELEASE_POLL=0 RELEASE_WAIT_LIMIT="${LIMIT:-20}" \
        packaging/release.sh cut v1.2.3 >"$t/out" 2>&1
}
fail() { echo "release-test: $*" >&2; cat "$t/calls" "$t/out" >&2; exit 1; }
says() { grep -qF -- "$1" "$t/out" || fail "the cut does not say: $1"; }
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

if run_cut "completed failure"; then fail "a run that fails passes the cut"; fi
says "the run's failed log"
uncancelled
untagged

# The limit passes with the run queued: it is cancelled, then the tag goes.
if (LIMIT=0 run_cut "queued "); then fail "a run still queued at the limit passes the cut"; fi
says "still 'queued '"
grep -qx "run cancel $(cat "$t/n") tag:there" "$t/calls" || fail "the run was not cancelled before the tag went"
untagged

# The dispatched run never shows: the newest before it is not this cut's.
if (NO_RUN=yes LIMIT=0 run_cut "queued "); then fail "a cut without a run passes"; fi
says "no release.yml run of docfit v1.2.3"
uncancelled
untagged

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
echo "release-test: ok"
