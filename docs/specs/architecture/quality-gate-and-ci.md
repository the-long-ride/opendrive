---
schema_version: 1
id: "architecture.quality-gate"
title: "Quality Gate, Desktop Launcher, and CI Scripts"
kind: "architecture"
status: "verified"
summary: "Node.js scripts enforcing LOC/compression limits, static safety checks, cross-OS desktop binary launching, PR change routing, release packaging, and 95% coverage gates."
tags: ["ci", "quality-gate", "lint", "loc", "coverage", "desktop-launch"]
source_paths: [".github/workflows/quality-gate.yml",".github/workflows/release.yml","Cargo.toml","crates/opendrive-app/src/runtime/uninstall.rs","crates/opendrive-app/src/runtime/uninstall/environment.rs","crates/opendrive-app/src/runtime/uninstall/environment_tests.rs","crates/opendrive-app/src/runtime/uninstall/profile_tests.rs","crates/opendrive-app/src/runtime/uninstall/tests.rs","crates/opendrive-auth/src/windows_keyring.rs","scripts/ci-changes.mjs","scripts/generate-release-notes.mjs","scripts/launch-desktop.mjs","scripts/lib/desktop-launch.mjs","scripts/lib/source-policy.mjs","scripts/lint.mjs","scripts/loc-lint.mjs","scripts/release-gate.sh","scripts/test-coverage-node.mjs","scripts/test-coverage-rust.mjs","scripts/test/ci-changes.test.mjs","scripts/test/desktop-launch.test.mjs","scripts/test/lint.test.mjs","scripts/test/loc-lint.test.mjs","scripts/test/quality-gate.test.mjs","scripts/test/release-gate.test.mjs","scripts/test/release-notes.test.mjs","scripts/test/release-packaging.test.mjs","scripts/test/source-policy.test.mjs","scripts/test/validate-specs.test.mjs","scripts/validate-specs.mjs","scripts/windows/build-installer.ps1","scripts/windows/installer.nsi","scripts/windows/stop-opendrive.ps1","scripts/windows/test-installer-upgrade.ps1"]
related_specs: ["architecture.workspace-overview", "feature.control-center-ui", "interface.cli-http-bridge"]
last_doc_update_at: "2026-12-18T08:38:27.287Z"
last_verified_at: "2026-12-18T08:38:27.287Z"
last_verified_code_commit: "unavailable"
last_source_change_commit: "unavailable"
last_source_change_at: "2026-12-18T08:38:27.287Z"
source_fingerprint: "sha256:6325cbc5340888e973f5dd5f24a4bbeb1d2b5870eb0a55dad111e20d343afa4b"
---
# Quality Gate, Desktop Launcher, and CI Scripts

## Purpose and boundaries
Quality-gate jobs and release-note generation install Node.js 26 LTS for repository scripts. External actions are pinned to full commit SHAs with their upstream release tags as comments. These pins do not override each action's declared runtime (the current JavaScript action releases use Node 24). The Rust toolchain still selects stable and release builds still exchange the same named archives.
Provides cross-OS desktop launch helpers, policy linters, PR area classification, and 95% Node/Rust test coverage runners under `scripts/`.

- **In scope**: Cross-OS `cargo build` + native desktop launcher (`launch-desktop.mjs`, `lib/desktop-launch.mjs`), PR diff area routing (`ci-changes.mjs`), source LOC and anti-compression enforcement (`source-policy.mjs`, `loc-lint.mjs`), static safety checks (`lint.mjs`), `c8` / `cargo llvm-cov` coverage gates (`test-coverage-node.mjs`, `test-coverage-rust.mjs`), and release tag validation (`release-gate.sh`).
- **Out of scope**: Prettier and Knip internals and the Rust crate test suites.

## Observable behavior
- **Cross-OS desktop launcher (`launch-desktop.mjs`, `lib/desktop-launch.mjs`)**: Resolves `target/debug/opendrive.exe` on `win32` or `target/debug/opendrive` on POSIX (`resolveDesktopBinary`), builds `opendrive-app` (`cargo build -p opendrive-app`), spawns the native binary with `['ui', ...extraArgs]` (forwarding CLI arguments), and cleanly terminates the child process on `SIGINT`/`SIGTERM` (`taskkill /T /F` on `win32`, `SIGTERM` on POSIX).
- **PR change classifier (`ci-changes.mjs`)**: Normalizes paths and inspects `git diff --name-only <BASE_SHA>...HEAD` on `pull_request` events (`GITHUB_OUTPUT`). Docs, `assets/**`, `.agents/**`, `.md`/`.txt`/`.rst`, and `LICENSE` trigger neither (`paths-ignore` also skips CI and Quality Gate runs on doc/asset-only PRs and pushes); `crates/**` and Rust root manifests trigger `rust`; `scripts/**` and Node root configs (`package.json`, `package-lock.json`, `knip.json`) trigger `node`; workflows/unknown root files trigger both. Non-PR events default to `{ node: true, rust: true }`.
- **Spec validation (`validate-specs.mjs`)**: Cross-platform LF-normalized (`\r\n` -> `\n`) YAML frontmatter, link, `INDEX.md` reachability, and SHA-256 `source_fingerprint` validator (`npm run validate:specs`, wired into `npm run test:gate`, and `static-checks`).
- **Source LOC & safety lint (`source-policy.mjs`, `loc-lint.mjs`, `lint.mjs`)**:
  - `loc-lint.mjs` scans `git ls-files -z --cached --others --exclude-standard` (all tracked and untracked non-gitignored files), applying `LIMITS` strictly with zero exceptions (300 lines for `.rs`; 350 lines for `.ts`/`.mjs`; 400 lines for `.css`/`.html`) while excluding generated directories (`dist`, `target`, `node_modules`, etc.), data/binary/doc extensions, and generated suffixes. Rejects lines `> 500` chars with `>= 20` `;`/`{`/`}` tokens (`looksArtificiallyCompressed`).
  - `lint.mjs` walks `src`, `apps`, `packages`, and `scripts` (ignoring build/output dirs), rejects `eval(` and `child_process...exec(`, runs `oxlint` (`no-unused-vars`, `no-unused-private-class-members`, `no-unused-labels`) across collected JS/TS files, and verifies every Cargo `[workspace.package]` field and `[workspace.dependencies]` entry is referenced by at least one member `crates/*/Cargo.toml`.
- **Coverage gates (`test-coverage-node.mjs`, `test-coverage-rust.mjs`)**:
  - Node gate runs `c8` with `--check-coverage` at `95%` minimum for lines, statements, functions, and branches across `scripts/test/*.test.mjs`, excluding `scripts/test/**`, `scripts/launch-desktop.mjs`, and `scripts/test-coverage-*.mjs`.
  - Rust gate runs `cargo llvm-cov --workspace --locked` at `95%` minimum for lines, functions, and regions, ignoring `main.rs`, `types.rs`, `keyring.rs`, `fuse_sys.rs`, `cfapi_sys.rs`, and `shell/{window,tray,tray_loop}.rs`.
- **Release tag gate & notes (`release-gate.sh`, `generate-release-notes.mjs`)**: `release-gate.sh` supports `ARTIFACT_ONLY=true` (emitting `v{version}-manual-{sha7}`), validates semver tags (accepting annotated `refs/tags/${tag}^{commit}` targets that are ancestors of `refs/remotes/origin/main`), verifies `Cargo.toml` `[workspace.package]` `version`, and writes `tag`, `version`, and `ref_sha` to `GITHUB_OUTPUT`. `generate-release-notes.mjs` renders collapsible `<details>` changelog sections without redundant version headings, direct download links for all OS installers/portables, and a clickable GitHub avatar + `@username` contributor flow layout.

- Linux AppImage packaging verifies the SHA-256 of tagged tool and runtime downloads and supplies the runtime explicitly to appimagetool.

Installer versions, the app’s About version, and release notes use the same Cargo workspace version. A version bump updates the local crate constraints and Cargo.lock; it does not create a Git tag or publish installers.

## Code map
- `Cargo.toml` — Canonical app and workspace crate version inherited by the desktop app.
- `scripts/windows/build-installer.ps1` — Shared Windows release command for local builds and CI. Builds the x64 binary, packages setup and ZIP, and prints source provenance and the setup SHA-256.
- `scripts/windows/installer.nsi` — NSIS installer and uninstaller definition compiled by the shared command.
- `scripts/windows/test-installer-upgrade.ps1` — Runs a compiled silent upgrade with isolated registry and shortcut paths. Checks that setup replaces the installed executable and leaves an unrelated portable process running.
- `scripts/launch-desktop.mjs` — Cross-OS VS Code `F5` / `npm run desktop` launcher building and starting the native `opendrive` binary.
- `scripts/lib/desktop-launch.mjs` — Pure binary-path and argv helpers (`resolveDesktopBinary`, `buildCargoBuildArgs`, `buildDesktopArgs`).
- `scripts/ci-changes.mjs` — `normalizePath`, `classifyChanges`, `getPrChangedFiles`, and GitHub Actions output writer.
- `scripts/lib/source-policy.mjs` — `LIMITS`, `EXCLUDED_SEGMENTS`, `EXCLUDED_EXTENSIONS`, `sourceLimit`, `countPhysicalLines`, `looksArtificiallyCompressed`.
- `scripts/lint.mjs` — Static scanner banning `eval(` and `child_process` `exec(`, enforcing unused-symbol checks via `oxlint`, and verifying Cargo workspace manifest fields/dependencies are used by member crates.
- `scripts/loc-lint.mjs` — Zero-exception tracked + untracked file runner enforcing `sourceLimit` and `looksArtificiallyCompressed`.
- `scripts/windows/installer.nsi` — Windows setup shows two full-width checkboxes with visible descriptions on the Installation options page. Start at sign-in defaults to on when no preference is saved. The installer and app record explicit choices in the per-user install registration. Desktop shortcuts stay opt-in. Setup checks for running processes at the installed executable path before replacing it. Interactive upgrades offer automatic shutdown, manual closure followed by Retry, or Cancel. A copy failure also offers Retry in the same setup session. Silent upgrades attempt shutdown and return a nonzero exit code if shutdown or replacement fails. Setup registers the installed payload size as `EstimatedSize` and offers to open OpenDrive on the Finish page, checked by default. The two uninstall cleanup choices preserve files in sync folders.
- `scripts/windows/stop-opendrive.ps1` — Matches the full executable path and ignores exited processes that Windows still enumerates. Check-only mode reports a running process without closing it. Shutdown mode requests a window close, gives matching processes a shared two-second grace period, force-stops survivors, and waits up to one second for them to exit.
- `scripts/release-gate.sh` — Release tag validation and gate script.
- `scripts/generate-release-notes.mjs` — GitHub Release body generator (changelog extract, direct asset links, clickable contributor avatar flow layout).
- `scripts/test-coverage-node.mjs` — `collectTestFiles` and `runNodeCoverage` invoking `c8` at 95% thresholds.
- `scripts/test-coverage-rust.mjs` — `runRustCoverage` invoking `cargo llvm-cov` at 95% thresholds with platform/window-loop exclusions.
- `scripts/validate-specs.mjs` — `computeSourceFingerprint` (LF-normalized SHA-256) and `validateSpecs` (`npm run validate:specs`).
- `scripts/test/desktop-launch.test.mjs` — Tests covering cross-OS executable path resolution and cargo/app CLI argument builders.
- `scripts/test/ci-changes.test.mjs` — Tests covering path normalization, change routing, and temporary-repo CLI execution.
- `scripts/test/lint.test.mjs` — Tests covering clean passes, `eval`/`exec` bans, `oxlint` unused-symbol checks, and Cargo workspace manifest unused checks.
- `scripts/test/loc-lint.test.mjs` — Tests covering tracked & untracked limit failures, gitignored/excluded paths & extensions, compressed lines, and non-git error exit.
- `scripts/test/quality-gate.test.mjs` — Policy tests validating zero-exception `loc-lint.mjs`, `package.json`, `.github/workflows/quality-gate.yml`, `rust-toolchain.toml`, `.gitignore`, `.prettierignore`, `.vscode/launch.json`, and `knip.json`.
- `scripts/test/release-gate.test.mjs` — Tests covering `release-gate.sh` tag and dispatch behavior.
- `scripts/test/release-notes.test.mjs` — Tests covering changelog extraction, download link tables, contributor avatars/flow HTML, and CLI execution.
- scripts/test/release-packaging.test.mjs — Tests verifying GitHub README logo URL, the-long-ride author metadata, generated PNG/ICO icon headers, macOS iconset script rules, Windows installer checkbox defaults, startup cleanup, exact-path process detection and shutdown with a network-independent sleep-process fixture, manual close and retry, and OD-* coverage across error-codes.md and llm.txt.
- `scripts/test/source-policy.test.mjs` — Tests verifying language limits, exclusions, physical line counting, and compression detection.
- `scripts/test/validate-specs.test.mjs` — Tests verifying CRLF/LF fingerprint equivalence, valid spec trees, frontmatter/link errors, and CLI exit codes.

## Verification
The v0.4.0 Windows full gate passed 48 Node tests and 411 Rust tests. Rust measured 95.02% region, 95.21% function, and 96.43% line coverage. An isolated silent upgrade verified process selection, executable replacement, and the Installed Apps record.
- Note: `scripts/launch-desktop.mjs` and `scripts/test-coverage-*.mjs` are excluded from `c8` coverage enforcement; `scripts/test/quality-gate.test.mjs` statically asserts threshold flags, launch config, and workflow alignment.

## Related documentation
- [Workspace overview](../architecture/workspace-overview.md)
- [Native Control Center Desktop UI](../features/control-center-ui.md)
- [CLI and synchronous control bridge](../interfaces/cli-and-http-bridge.md)
