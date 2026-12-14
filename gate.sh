#!/bin/sh
# The fast gate (factorium.toml): fmt, Flux (verify.sh), clippy, then slimfit runs the tests once and checks them against .slimfit/baseline.json, then the doctests, then truefit check judges the stand-ins and promises, then the built docfit checks this repo's own documents, then the release script short of publishing.
set -eu
cd "$(dirname "$0")"
# The gate runs on the Rust nightly the installed flux-toolchain names, the
# one Flux runs on (`./verify.sh --toolchain`), whatever rust-toolchain.toml,
# the release's, pins.
PATH="$HOME/.cargo/bin:$PATH"
RUSTUP_TOOLCHAIN=$(./verify.sh --toolchain)
export PATH RUSTUP_TOOLCHAIN

cargo fmt --all --check
# Flux runs alone, before anything else is built: every function of every
# pure crate checked, none trusted or ignored (`agent-cli help flux`).
./verify.sh --gate
cargo clippy --workspace --all-targets --quiet -- -D warnings
slimfit check
# The doctests, which nextest does not run.
cargo test --quiet --doc --workspace
# Every tie truefit judges without the real system, in one run (`truefit
# check --help`): each stand-in found declared and answering its cases, each
# promise of the ADRs checked by its test; none yet, so it passes. Real runs
# are `truefit next --all`'s, at idle. A truefit older than 0.1.44, the first
# with `check`, is refused naming the upgrade (`agent-cli help gate`).
truefit_said=$(truefit --version 2>&1) || truefit_said="no truefit: $truefit_said"
truefit_has=$(printf '%s\n' "$truefit_said" | sed -n 's/^truefit \([0-9]*\.[0-9]*\.[0-9]*\).*/\1/p')
if [ "$(printf '%s\n' 0.1.44 "$truefit_has" | sort -t. -k1,1n -k2,2n -k3,3n | sed -n 1p)" != 0.1.44 ]; then
    echo "gate: \`truefit check\` needs truefit 0.1.44 or newer, and this is: $truefit_said. Upgrade it: brew upgrade sunfmin/tap/truefit (or brew install sunfmin/tap/truefit)." >&2
    exit 1
fi
truefit check >/dev/null || truefit check
cargo build --quiet
./target/debug/docfit check
# The release script, as far as it goes without publishing.
sh -n packaging/release.sh
for good in v0.1.0 v1.22.333; do packaging/release.sh check-tag "$good"; done
for bad in "" v1 v1.2 1.2.3 v1.2.3.4 v1..3 v1.2.x "v1.2.3;x"; do
    if packaging/release.sh check-tag "$bad" 2>/dev/null; then echo "gate: release.sh takes \"$bad\""; exit 1; fi
done
for bad in "" "The x binary: parses a command" "docfit keeps documents" "Keeps documents." "$(printf 'x%.0s' $(seq 81))"; do
    if packaging/release.sh check-desc "$bad" 2>/dev/null; then echo "gate: release.sh takes the desc \"$bad\""; exit 1; fi
done
packaging/release.sh check-desc "$(printf 'x%.0s' $(seq 80))"
sh packaging/release-test.sh
DIST=.slimfit/out/dist packaging/release.sh dry
# Without tags (factorium's promotion clone), a build still stamps the
# development form: Cargo.toml's version + the commit count + the hash.
tagless=$PWD/.slimfit/out/tagless
rm -rf "$tagless"
git clone --quiet --no-tags . "$tagless"
CARGO_TARGET_DIR=$PWD/.slimfit/out/tagless-target cargo build --release --quiet --manifest-path "$tagless/Cargo.toml"
want="docfit $(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)+$(git -C "$tagless" rev-list --count HEAD).g$(git -C "$tagless" rev-parse --short HEAD)"
said=$(.slimfit/out/tagless-target/release/docfit --version)
[ "$said" = "$want" ] || { echo "gate: a tagless clone says '$said', not '$want'"; exit 1; }
echo "gate: ok"
