#!/bin/sh
# The fast gate (factorium.toml): fmt, Flux (verify.sh), clippy, then slimfit runs the tests once and checks them against .slimfit/baseline.json, then the doctests, then truefit checks the stand-ins, then the built docfit checks this repo's own documents, then the release script short of publishing.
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
# Each stand-in answers every case of its contract (truefit.toml); none is declared yet.
truefit contract >/dev/null || truefit contract
cargo build --quiet
./target/debug/docfit check
# The release script, as far as it goes without publishing.
sh -n packaging/release.sh
for good in v0.1.0 v1.22.333; do packaging/release.sh check-tag "$good"; done
for bad in "" v1 v1.2 1.2.3 v1.2.3.4 v1..3 v1.2.x "v1.2.3;x"; do
    if packaging/release.sh check-tag "$bad" 2>/dev/null; then echo "gate: release.sh takes \"$bad\""; exit 1; fi
done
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
