# Contributing

## Build

```bash
cargo build --workspace
cargo test --workspace
cargo run -p opendrive-app -- --self-check
```

### Windows setup

From PowerShell 7 with Rust's Windows x64 target and NSIS installed:

```powershell
./scripts/windows/build-installer.ps1 -VerifyUpgrade
```

The command used by the release workflow writes setup and portable artifacts to
`dist/` and prints the source branch, commit, working-tree status, setup path,
and SHA-256. The upgrade check uses temporary processes, folders, and Windows
registry keys. Pass `-Nsis` if the compiler is outside the standard install
directory and absent from PATH.

## Layout

See [docs/architecture.md](docs/architecture.md). Keep UI and OS frontends thin; business logic in core/sync.

## License policy

`deny.toml` allow-list only. No GPL (e.g. no WinFsp).

## PRs

- `cargo fmt` + `clippy -D warnings`
- Tests for store/sync changes
- Do not commit secrets or real OAuth tokens
