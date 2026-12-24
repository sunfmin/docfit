#!/bin/sh
# One version of docfit (sunfmin/homebrew-tap README is the contract): this repo builds it; sunfmin/homebrew-tap's
# release workflow signs, notarizes and publishes it. factorium.toml's [cut]
# runs `packaging/release.sh prepare $FACTORIUM_VERSION` as its step and
# `publish` as its wait, off the host's heavy queue, in one worktree at the
# base's tip, then factorium tags what they left at HEAD and `brew upgrade`s
# the formula.
#
#   release.sh build <vX.Y.Z> <outdir>
#                             build aarch64 and x86_64 with the tag's version
#                             stamped (build.rs, DOCFIT_RELEASE; Cargo.toml is
#                             not edited), `lipo -create` them, check the
#                             universal binary says the version: <outdir> holds
#                             `docfit` and the formula `docfit.rb`, its url and
#                             sha256 left as @URL@ and @SHA256@ for the tap to
#                             fill in. Signs nothing, needs no secret.
#   release.sh prepare <vX.Y.Z>  the cut's part that uses this host: build into
#                             dist/. Tags nothing, runs nothing of the tap's;
#                             leaves in target/cut what publish reads
#   release.sh publish <vX.Y.Z>  the cut's part that waits, after prepare in the
#                             same tree at the same commit: push the tag to
#                             origin, run the tap's
#                             release.yml on it and wait for that run, bounded
#                             (RELEASE_WAIT_LIMIT seconds from publish's start,
#                             default 2400; RELEASE_POLL seconds between polls,
#                             default 5 for the run to appear, 15 for it to
#                             end; a gh poll that fails is tried again). A run
#                             with a job GitHub never gave a runner, and none
#                             that ran and failed, is run again on the same
#                             tag while the limit leaves time; any other red
#                             run fails the cut. Exit 75 when only a
#                             runner kept it from a green one within the
#                             limit, for factorium to cut again. Then
#                             fail unless the tap's formula says the version,
#                             the archive it names downloads at its sha256, and
#                             `signed` takes the binary in it. One that ends
#                             early cancels the run it last dispatched, if that
#                             has not completed; however it ends, it then takes
#                             away the tag it pushed, but on TERM, which leaves
#                             both while that run goes on or is green, else
#                             takes the tag away. Publishes nothing from this
#                             host
#   release.sh cut <vX.Y.Z>   prepare, then publish, the limit counted from the
#                             cut's start
#   release.sh signed <file>  exit 0 if the file is universal and its signature
#                             verifies, with Developer ID Application authority
#                             and a TeamIdentifier; else 1, saying why
#   release.sh check-tag <vX.Y.Z>  exit 0 if cut would take the version, 2 if not
#   release.sh dry            what the gate runs: build at the development form
#                             X.Y.Z+<commits>.g<commit>[.dirty], check the
#                             formula, publish nothing
#   release.sh check-desc <desc>  exit 0 if a formula may carry the desc, 2,
#                             saying why, if not
#
# The formula's desc is Cargo.toml's description, its one home; build refuses
# one check-desc refuses. Exactly when the repo holds skills/docfit/SKILL.md,
# an agent's tool, the formula's class opens with `# audience: agent` and
# `# agent-when: <the skill's description>`, the skill its one home; build
# refuses a description that does not begin `Use when`.
#
# DIST names another directory than dist/.
set -eu
cd "$(dirname "$0")/.."

# A cut runs under factorium's daemon, whose PATH may lack rustup's
# ~/.cargo/bin. Put it last, so a cargo already on PATH still comes first;
# `build` puts the pinned toolchain's own bin first below.
PATH="$PATH:$HOME/.cargo/bin"
export PATH

REPO=https://github.com/sunfmin/docfit
TAP=sunfmin/homebrew-tap
TARGETS="aarch64-apple-darwin x86_64-apple-darwin"
DIST=${DIST:-dist}
# EX_TEMPFAIL, how a cut tells factorium its release host had no room
# (`factorium help factorium-toml`, [cut]).
NO_ROOM=75

usage() {
    echo "usage: release.sh build <vX.Y.Z> <outdir> | prepare <vX.Y.Z> | publish <vX.Y.Z> | cut <vX.Y.Z> | signed <file> | dry | check-tag <vX.Y.Z> | check-desc <desc>" >&2
    exit 2
}

# check_tag <tag>: a version tag vX.Y.Z, or usage.
check_tag() {
    case "$1" in
    v*[!0-9.]* | v*..* | v.* | v*.) usage ;;
    v[0-9]*.[0-9]*.[0-9]*) ;;
    *) usage ;;
    esac
    case "$1" in v*.*.*.*) usage ;; esac
}

# check_desc <desc>: refuses, saying why, a desc that is empty, over 80
# characters, starts with the tool's name, says "binary" or "parses a
# command", or ends with a period.
check_desc() {
    why=
    case "$1" in
    '') why="is empty" ;;
    [Dd]ocfit*) why="starts with the tool's name" ;;
    *binary* | *"parses a command"*) why="says 'binary' or 'parses a command'" ;;
    *.) why="ends with a period" ;;
    esac
    [ -n "$why" ] || [ "${#1}" -le 80 ] || why="is over 80 characters (${#1})"
    [ -z "$why" ] || {
        echo "release: the formula's desc '$1' $why" >&2
        exit 2
    }
}

# desc: Cargo.toml's [package] description, checked.
desc() {
    d=$(sed -n '/^\[package\]/,/^\[/s/^description = "\(.*\)"$/\1/p' Cargo.toml)
    check_desc "$d"
    echo "$d"
}

# when: the skill's frontmatter description, on its one line; refused, saying
# why, unless it begins `Use when`: when an agent should reach for docfit.
when() {
    w=$(sed -n '1{/^---$/!q;};2,/^---$/s/^description:[[:space:]]*//p' skills/docfit/SKILL.md | head -n1)
    case "$w" in
    "Use when"*) echo "$w" ;;
    *)
        echo "release: skills/docfit/SKILL.md's description does not begin with \`Use when\`, saying when an agent should reach for docfit: $w" >&2
        exit 2
        ;;
    esac
}

# toolchain: the toolchain rust-toolchain.toml pins (the one the gate passed)
# with both targets, its own bin first on PATH: a `cargo` ahead of rustup's
# there (Homebrew's) has no Intel target, and rustup's proxy is not enough, as
# the cargo it starts still finds the `rustc` that is first on PATH. Installs
# it and adds a missing target (into ~/.rustup): the tap's runner has neither.
toolchain() {
    command -v rustup >/dev/null || {
        echo "release: building both arches needs rustup (https://rustup.rs)" >&2
        exit 1
    }
    rustup toolchain install --no-self-update >/dev/null
    # shellcheck disable=SC2086 # the targets are words
    rustup target add $TARGETS >/dev/null
    PATH="$(dirname "$(rustup which cargo)"):$PATH"
    export PATH
}

# build <release or empty> <outdir>: the universal binary and the formula in
# <outdir>; answers (in $version) the version the binary says. An empty
# release builds the development form.
build() {
    desc=$(desc) || exit 2
    marks=
    if [ -f skills/docfit/SKILL.md ]; then
        when=$(when) || exit 2
        marks="  # audience: agent
  # agent-when: $when
"
    fi
    toolchain
    # build.rs takes a set DOCFIT_RELEASE, even an empty one, as the version.
    if [ -n "$1" ]; then export DOCFIT_RELEASE="$1"; else unset DOCFIT_RELEASE; fi
    slices=
    for target in $TARGETS; do
        cargo build --release --locked --quiet -p docfit --target "$target"
        slices="$slices target/$target/release/docfit"
    done
    rm -rf "$2"
    mkdir -p "$2"
    # shellcheck disable=SC2086 # the slices are paths without spaces
    lipo -create -output "$2/docfit" $slices
    archs=$(lipo -archs "$2/docfit")
    [ "$archs" = "x86_64 arm64" ] || {
        echo "release: $2/docfit holds '$archs', not 'x86_64 arm64'" >&2
        exit 1
    }
    version=$("$2/docfit" --version | sed 's/^docfit //')
    [ -z "$1" ] || [ "$version" = "$1" ] || {
        echo "release: $2/docfit --version says 'docfit $version', not 'docfit $1'" >&2
        exit 1
    }
    cat >"$2/docfit.rb" <<FORMULA
class Docfit < Formula
${marks}  desc "$desc"
  homepage "$REPO"
  version "$version"

  on_macos do
    url "@URL@"
    sha256 "@SHA256@"
  end

  on_linux do
    on_arm do
      url "https://github.com/sunfmin/homebrew-tap/releases/download/docfit-v$version/docfit-$version-linux-arm64.tar.gz"
      sha256 "@FIT_ARM64_SHA256@"
    end
    on_intel do
      url "https://github.com/sunfmin/homebrew-tap/releases/download/docfit-v$version/docfit-$version-linux-x86_64.tar.gz"
      sha256 "@FIT_X86_64_SHA256@"
    end
  end

  def install
    bin.install "docfit"
  end

  test do
    assert_equal "docfit #{version}", shell_output("#{bin}/docfit --version").strip
  end
end
FORMULA
    ruby -c "$2/docfit.rb" >/dev/null
}

# signed <file>: fails, saying why, unless the file is universal, its
# signature verifies, and `codesign -dv` names Developer ID Application
# authority and a TeamIdentifier.
signed() {
    archs=$(lipo -archs "$1" 2>&1) || archs=
    said=$(codesign -dv --verbose=4 "$1" 2>&1) || true
    if [ "$archs" = "x86_64 arm64" ] && codesign --verify --strict "$1" 2>/dev/null &&
        echo "$said" | grep -q '^Authority=Developer ID Application: ' &&
        echo "$said" | grep -Eqx 'TeamIdentifier=[A-Z0-9]{10}'; then
        echo "release: $1 is universal and signed: $(echo "$said" | grep -m1 '^Authority='), $(echo "$said" | grep '^TeamIdentifier=')"
        return 0
    fi
    echo "release: $1 is not a universal binary signed with Developer ID Application: lipo -archs says '$archs', codesign -dv --verbose=4 says:" >&2
    echo "$said" | grep -E '^(Authority|TeamIdentifier|Signature|CodeDirectory)|not signed|No such file' >&2 || true
    return 1
}

# push_tag <tag>: origin has <tag> on HEAD. factorium's own tag step tags
# HEAD after the cut and fails on a tag origin already holds, so a tag this
# cut pushed is taken away again when the cut ends (end_cut), but on a TERM
# that leaves its run (stopped). $pushed is set before the push, as TERM may
# come as it ends.
push_tag() {
    head=$(git rev-parse HEAD)
    # An annotated tag's peeled line (^{}) comes after it: the last line is the commit.
    there=$(git ls-remote origin "refs/tags/$1" "refs/tags/$1^{}" | tail -n1 | cut -f1)
    if [ -z "$there" ]; then
        pushed=yes
        git push --quiet origin "$head:refs/tags/$1" || {
            pushed=''
            exit 1
        }
    elif [ "$there" != "$head" ]; then
        echo "release: origin's $1 is on $there, not HEAD ($head)" >&2
        exit 1
    fi
}

# latest_run <tag>: the id of the newest run of the tap's release.yml on
# docfit <tag>, or nothing.
latest_run() {
    gh run list -R "$TAP" --workflow release.yml --event workflow_dispatch --limit 50 \
        --json databaseId,displayTitle \
        --jq "[.[] | select(.displayTitle == \"docfit $1\") | .databaseId] | max // empty"
}

# run_jobs <run>: the run's jobs, a line each: its id and how it went:
# `skipped`, `unstarted` (GitHub gave it no runner, and it ran no step), else
# the conclusion of a job that ran, `null` while it goes on. Nothing when they
# cannot be read in 5 tries: a read that fails prints the error's body on
# stdout, --jq not applied, so only one that succeeded is printed.
run_jobs() {
    for _ in 1 2 3 4 5; do
        jobs=$(gh api "repos/$TAP/actions/runs/$1/jobs" \
            --jq '.jobs[] | "\(.id) \(if .conclusion != "skipped" and (.runner_id // 0) == 0 and .steps == []
                then "unstarted" else .conclusion end)"') && echo "$jobs" && return
        echo "release: the jobs of run $1 could not be read; trying again" >&2
        sleep "${RELEASE_POLL:-5}"
    done
}

# annotations <jobs>: what GitHub says of each job, a line each: the only
# reason there is for a job that never ran, which has no log.
annotations() {
    echo "$1" | while read -r job _; do
        [ -z "$job" ] || gh api "repos/$TAP/check-runs/$job/annotations" \
            --jq '.[] | "release: " + .annotation_level + ": " + .message' </dev/null || true
    done
}

# lacked_runner <jobs>: exit 0 if a job was never given a runner and none that
# ran failed: one that ran is green, or was cancelled with its run's others.
lacked_runner() {
    echo "$1" | grep -q ' unstarted$' &&
        ! echo "$1" | grep -Eqv ' (unstarted|skipped|success|cancelled)$'
}

# awaits_runner <jobs>: exit 0 if a job waits for a runner and each that had one
# is green.
awaits_runner() {
    echo "$1" | grep -q ' unstarted$' &&
        ! echo "$1" | grep -Eqv ' (unstarted|skipped|success)$'
}

# none_failed <jobs>: exit 0 if each job is green, goes on or waits for a runner.
none_failed() {
    ! echo "$1" | grep -Eqv ' (unstarted|skipped|success|null)$'
}

# in_time: the limit is not up.
in_time() {
    [ $(($(date +%s) - started)) -lt "$limit" ]
}

# dispatch: runs the tap's release.yml on $tag, and answers (in $run) its run:
# the newest, once that is not $before.
dispatch() {
    # A call that fails may still have started a run, which end_cut looks for.
    dispatched=asked ended='' run=''
    gh workflow run release.yml -R "$TAP" -f repo=docfit -f "tag=$tag"
    dispatched=yes
    while :; do
        found=$(latest_run "$tag") || {
            echo "release: gh run list failed; trying again" >&2
            found=
        }
        [ -n "$found" ] && [ "$found" != "$before" ] && run=$found && break
        in_time || {
            echo "release: no release.yml run of docfit $tag in $TAP after ${limit}s$lost" >&2
            exit 1
        }
        sleep "${RELEASE_POLL:-5}"
    done
    echo "release: waiting for https://github.com/$TAP/actions/runs/$run"
}

# end_cut, on the cut's exit: a run it dispatched that has not completed is
# cancelled first, so no run is left building a tag that is gone; then the
# tag it pushed is taken away. The run that was newest before the dispatch is
# not the cut's, and is never cancelled.
end_cut() {
    trap '' TERM
    rm -rf "$published"
    if [ -n "$dispatched" ] && [ -z "$ended" ]; then
        [ -n "$run" ] || run=$(latest_run "$tag") || run=
        if [ -n "$run" ] && [ "$run" != "$before" ]; then
            gh run cancel "$run" -R "$TAP" >/dev/null ||
                echo "release: could not cancel run $run: gh run cancel $run -R $TAP" >&2
        else
            echo "release: no release.yml run of docfit $tag in $TAP found to cancel" >&2
        fi
    fi
    [ "$pushed" != yes ] || git push --quiet origin ":refs/tags/$tag"
}

# stopped, on TERM, which factorium sends every process of the cut as its
# limit is up or its daemon stops, KILL 2s later: too short to cancel a run and
# take its tag away. So a run that goes on, or is green, is left with its tag,
# and factorium waits for the version the tag names. With no run known to be
# there nothing would publish it, and the tag alone is taken away (end_cut).
stopped() {
    trap '' TERM
    if [ "$dispatched" = yes ] && [ "$ended" != red ]; then
        pushed=''
        echo "release: stopped: docfit $tag is left to its run, with its tag: https://github.com/$TAP/actions${run:+/runs/$run}" >&2
    fi
    dispatched=''
    exit 143
}

# prepare: the cut up to its tag, and in target/cut/of the version and commit
# it is of. Built here first: a tag goes out only on a commit that builds at
# its version.
prepare() {
    rm -rf target/cut
    build "${tag#v}" "$DIST"
    mkdir -p target/cut
    echo "$tag $(git rev-parse HEAD)" >target/cut/of
    echo "release: docfit $tag is prepared: packaging/release.sh publish $tag tags and publishes it"
}

# publish: the tag, the tap's run on it, and what that published. It exits
# NO_ROOM when the limit is up and all that was missing is a runner: factorium
# then cuts again by itself and tells nobody until its `cut_room_bound`. So
# nothing that someone must mend, or that someone did, may exit so.
publish() {
    [ "$(cat target/cut/of 2>/dev/null)" = "$tag $(git rev-parse HEAD)" ] || {
        echo "release: docfit $tag is not prepared at this commit: packaging/release.sh prepare $tag" >&2
        exit 1
    }
    version=${tag#v}
    before=$(latest_run "$tag")
    push_tag "$tag"
    dispatch
    while :; do
        state=$(gh run view "$run" -R "$TAP" --json status,conclusion --jq '.status + " " + .conclusion') || {
            echo "release: gh run view $run failed; trying again" >&2
            state=
        }
        case "$state" in
        "completed success")
            ended=green
            break
            ;;
        completed*)
            ended=red
            code=1
            jobs=$(run_jobs "$run")
            annotations "$jobs" >&2
            # One that lacked a runner ends in failure: one cancelled in the queue
            # was stopped by someone, and is not run again.
            if [ "$state" = "completed failure" ] && lacked_runner "$jobs"; then
                lost="${lost:-; GitHub gave no runner to run} $run"
                if in_time; then
                    echo "release: run $run of docfit $tag ended '$state', a job of it never given a runner: running it again" >&2
                    sleep "${RELEASE_POLL:-15}"
                    before=$run
                    dispatch
                    continue
                fi
                code=$NO_ROOM
            fi
            echo "release: run $run of docfit $tag ended '$state'$lost" >&2
            gh run view "$run" -R "$TAP" --log-failed >&2 || true
            exit "$code"
            ;;
        esac
        in_time || {
            echo "release: run $run of docfit $tag still '$state' after ${limit}s: gh run view $run -R $TAP$lost" >&2
            # Only `queued` and `in_progress` wait for a runner: `waiting` is for
            # someone's approval, `pending` for another run.
            case "$state" in
            queued* | in_progress*)
                jobs=$(run_jobs "$run")
                if awaits_runner "$jobs"; then
                    echo "release: GitHub gave a job of run $run no runner" >&2
                    exit "$NO_ROOM"
                fi
                # The runs lost before it took the time it needed.
                if [ -n "$lost" ] && none_failed "$jobs"; then
                    echo "release: run $run had too little of the limit left after the runs GitHub gave no runner" >&2
                    exit "$NO_ROOM"
                fi
                ;;
            esac
            exit 1
        }
        sleep "${RELEASE_POLL:-15}"
    done

    # What Homebrew installs now: the archive the tap's formula names, at its
    # sha256, holding a universal binary signed with Developer ID.
    formula=$published/docfit.rb
    gh api "repos/$TAP/contents/Formula/docfit.rb" -H 'Accept: application/vnd.github.raw' >"$formula"
    grep -qxF "  version \"$version\"" "$formula" || {
        echo "release: $TAP's Formula/docfit.rb is not docfit $version after run $run" >&2
        exit 1
    }
    # The signed macOS archive is first. Linux follows in its own block.
    url=$(sed -n 's/^ *url "\(.*\)"$/\1/p' "$formula" | head -n1)
    want=$(sed -n 's/^ *sha256 "\(.*\)"$/\1/p' "$formula" | head -n1)
    curl -fsSL --retry 3 -o "$published/docfit.tar.gz" "$url"
    got=$(shasum -a 256 "$published/docfit.tar.gz" | cut -d' ' -f1)
    [ "$got" = "$want" ] || {
        echo "release: $url is not at the sha256 the formula names, $want, but at $got" >&2
        exit 1
    }
    tar -xzf "$published/docfit.tar.gz" -C "$published" docfit
    signed "$published/docfit" || exit 1
    echo "release: docfit $tag is published ($(($(date +%s) - started))s)"
}

case "${1:-}" in
check-tag)
    [ $# -eq 2 ] || usage
    check_tag "$2"
    exit 0
    ;;
check-desc)
    [ $# -eq 2 ] || usage
    check_desc "$2"
    exit 0
    ;;
build)
    [ $# -eq 3 ] || usage
    check_tag "$2"
    build "${2#v}" "$3"
    echo "release: built docfit $version, universal, in $3"
    exit 0
    ;;
signed)
    [ $# -eq 2 ] || usage
    signed "$2" || exit 1
    exit 0
    ;;
dry)
    [ $# -eq 1 ] || usage
    build "" "$DIST"
    case "$version" in
    *[!0-9a-z.+]* | *+*+*) dev=no ;;
    [0-9]*.[0-9]*.[0-9]*+[0-9]*.g[0-9a-f]*) dev=yes ;;
    *) dev=no ;;
    esac
    [ "$dev" = yes ] || {
        echo "release: $DIST/docfit --version says '$version', not X.Y.Z+<commits>.g<commit>[.dirty]" >&2
        exit 1
    }
    grep -c '^  # audience: agent$' "$DIST/docfit.rb" | grep -qx "$([ -f skills/docfit/SKILL.md ] && echo 1 || echo 0)" || {
        echo "release: $DIST/docfit.rb's '  # audience: agent' does not match skills/docfit/SKILL.md" >&2
        exit 1
    }
    echo "release: dry ok (docfit $version, universal, $DIST)"
    exit 0
    ;;
prepare | publish | cut) [ $# -eq 2 ] || usage ;;
*) usage ;;
esac
check_tag "$2"
tag=$2
# The limit's start: publish's own, or the whole cut's.
started=$(date +%s)
# Room for two runs that lacked a runner (GitHub gives up after about 900s) and a
# green one, and in `cut` the build.
limit=${RELEASE_WAIT_LIMIT:-2400}
# dispatched: empty, `asked` while GitHub is asked for a run, then `yes`.
# ended: how that run ended, green or red, empty while it goes on.
# lost: names the runs with a job never given a runner, for the reason of a cut that fails.
pushed='' dispatched='' ended='' run='' before='' lost=''
published=$(mktemp -d)
trap end_cut EXIT
trap stopped TERM
case "$1" in
prepare) prepare ;;
publish) publish ;;
cut)
    prepare
    publish
    ;;
esac
