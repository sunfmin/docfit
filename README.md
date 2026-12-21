# docfit

Keeps a repo's documents each in its one home, within its budget: a CLI for AI coding agents, beside slimfit (code size and tests) and truefit (ties to the real system).

The manual is `docfit --help`, and it is the only copy.

Build and check: `./gate.sh`. It checks the pure crate `crates/docfit-core` with Flux through `./verify.sh`, which needs `brew install sunfmin/tap/flux-toolchain`.

Use Homebrew on macOS (Apple silicon or Intel) or Linux (ARM64 or x86_64).

```sh
brew install sunfmin/tap/docfit
```

On Windows x64 or Windows 11 on ARM with x64 emulation, run these commands in PowerShell. Add the bucket once.

```powershell
scoop bucket add sunfmin https://github.com/sunfmin/scoop-bucket
scoop install sunfmin/docfit
```

A release is cut by factorium (`[cut]` in factorium.toml runs `packaging/release.sh`, its `prepare`, then its `publish`).
`docfit --version` says `docfit X.Y.Z` for a release and `X.Y.Z+<commits>.g<commit>[.dirty]` for any other build.

Its own documents are registered in `docfit.toml`, and the gate runs `docfit check` on them.
