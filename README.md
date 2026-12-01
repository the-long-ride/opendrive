<p align="center">
  <img src="https://raw.githubusercontent.com/the-long-ride/opendrive/main/docs/assets/opendrive-logo.svg" alt="OpenDrive logo" width="96" height="96" />
</p>

<h1 align="center">OpenDrive</h1>

<p align="center">
  Free, open-source multi-account Google Drive desktop client (Rust).
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-ffffff?style=flat-square&labelColor=000000" alt="License MIT" /></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/Rust-Pure%20egui-ffffff?style=flat-square&labelColor=000000&logo=rust&logoColor=white" alt="Rust Pure egui" /></a>
  <a href="https://github.com/the-long-ride/opendrive/actions/workflows/quality-gate.yml"><img src="https://img.shields.io/github/actions/workflow/status/the-long-ride/opendrive/quality-gate.yml?branch=main&style=flat-square&color=ffffff&labelColor=000000&logo=githubactions&logoColor=white&label=Quality%20Gate" alt="Quality Gate" /></a>
  <a href="https://github.com/the-long-ride/opendrive/releases"><img src="https://img.shields.io/github/v/release/the-long-ride/opendrive?style=flat-square&color=ffffff&labelColor=000000&logo=github&logoColor=white&label=Release" alt="Release" /></a>
  <a href="https://github.com/the-long-ride/opendrive/releases"><img src="https://img.shields.io/github/downloads/the-long-ride/opendrive/total?style=flat-square&color=ffffff&labelColor=000000&logo=icloud&logoColor=white&label=Downloads" alt="Downloads" /></a>
  <a href="https://github.com/the-long-ride/opendrive/releases"><img src="https://img.shields.io/badge/Platforms-Win%20%C2%B7%20macOS%20%C2%B7%20Linux-ffffff?style=flat-square&labelColor=000000" alt="Platforms" /></a>
</p>

<p align="center">
  <img src="https://raw.githubusercontent.com/the-long-ride/opendrive/main/assets/demo-pictures/OpenDrive-Explorer.png" alt="OpenDrive Cloud Explorer demo" width="100%" />
</p>

## Setup & Connect Google Drive Account

- Follow the step-by-step [Connect Account Guide](docs/connect-account-guide.md) (or click **Setup Guide** inside the app's **Connect** drawer) to create your own free Google Cloud OAuth 2.0 Desktop credentials or Service Account JSON key.

## Why OpenDrive Exists

Google Drive has no official Linux desktop client, and many third-party tools either restrict multi-account mounting behind paid plans or route OAuth tokens through third-party servers. **OpenDrive** solves this with a free, open-source, pure-Rust desktop client (`eframe` / `egui`, zero WebView) using your own Google Cloud credentials (`SecretStore` OS keyring + AES-GCM `.odcred` backup) and on-demand lazy hydration.

## Driverless Native Mounting & Clean Quota Display

OpenDrive requires **no custom kernel drivers** (no WinFsp, Dokany, or macFUSE):

- **Windows:** Built-in Windows Cloud Files API (`CFAPI`) and driverless **This PC** Explorer namespace shortcut (cleaning up any legacy `subst` drive mapping) — automatically hiding storage quota labels when any configured account reports an unknown or unlimited quota
- **macOS:** Built-in localhost `NFSv3` (`nfsserve`)
- **Linux:** Standard userspace `FUSE3`

[GitHub Releases](https://github.com/the-long-ride/opendrive/releases/latest) provides a setup executable and portable ZIP for Windows x64, a DMG and portable ZIP for Apple Silicon macOS, and AppImage, Debian, and tarball packages for Linux x64.

On Windows, uninstalling keeps local data by default. **Clear data** removes downloaded caches and cached avatars. **Clear all OpenDrive data** also removes app settings, account records, pending upload staging, Windows Credential Manager entries managed by OpenDrive, managed MCP registrations and skills, and OpenDrive user environment variables. The uninstaller keeps files in sync folders and backups you exported.

## Features

- **Multi-account Cloud Explorer:** Browse **My Drive**, **Shared with me**, **Favorites**, and **Trash** in list or grid view. Search, use Back/Forward and Up, select multiple items, drag files in to upload, and copy, move, rename, or trash files. Favorites are account-scoped shortcuts organized in virtual folders. Trash supports browsing, restoring, and permanently deleting items after confirmation.
- **File details and collaboration:** The resizable **Details** panel is on by default and can be turned off in Settings. Preview supported text and images, inspect metadata, or view recent activity after separately authorizing [Drive Activity](docs/oauth-setup.md). See file revisions and owner information, copy Drive links, and share with multiple recipients with a result for each.
- **Sync and local files:** Hydrate files on demand, or use **Sync Down**, **Sync Up**, and **Sync Up & Clear Local**. OpenDrive verifies the cloud copy before clearing the local one. See folder sync badges and live transfer rates, and upload local-only files found in mounted folders.
- **Streaming and Open With:** Stream videos through a token-protected localhost endpoint with byte-range support. Choose default apps by file extension or media group, with a wildcard fallback.
- **MCP and AI Agent Setup:** Connect supported AI clients over stdio or authenticated localhost HTTP to browse Drive and view aggregate sync diagnostics. Sessions start read-only. Supported sync and file operations require an explicit, per-account write grant for the server process. Manage MCP registrations and the bundled skill separately in **Settings → AI Agent Setup**. See the [MCP guide](docs/mcp.md).
- **Languages and appearance:** Choose light or dark Bento, a system or custom UI font, and one of seven languages: English, Vietnamese, Spanish, Simplified Chinese, Japanese, Korean, or Russian.
- **Credentials and troubleshooting:** Connect using your own OAuth desktop credentials or a service account key. OpenDrive refreshes authorization automatically and supports OS keyring storage and encrypted `.odcred` backups. The **Terminal Log** masks credentials, **App Logs** provide searchable `OD-*` diagnostics, and **AI Support** supplies version-specific troubleshooting prompts.

## CLI Commands

```bash
opendrive ui                                      # Launch desktop Control Center (default)
opendrive status                                  # Show connected accounts & config path
opendrive explore <account> [remote_path]         # List Drive folder contents
opendrive sync-down <account> <remote_path>       # Download file or folder into local cache
opendrive sync-up <account> <local_path> [parent] # Upload file or folder recursively
opendrive sync-clear <account> <remote_path>      # Upload/verify remote, then clear local copy
opendrive open-item [--dry-run] <account> <path>  # Resolve or launch item via Open-With rules
opendrive stream [--probe] <account> <path>       # Print localhost 206 stream URL (or probe range)
opendrive rename <account> <remote_path> <name>   # Rename Cloud + Local file or folder
opendrive rm|delete <account> <remote_path>       # Trash on Drive and remove local copy
opendrive cp|copy <account> <remote_path> [dest]  # Copy Cloud + Local file or folder
opendrive mv|move <account> <remote_path> <dest>  # Move Cloud + Local file or folder
opendrive mcp --account <UUID>                     # Start the read-only MCP stdio server
opendrive agents list                             # List supported agent profiles and integrations
opendrive --self-check                            # Run built-in end-to-end runtime self-check
```

See the [MCP guide](docs/mcp.md) for client setup, authenticated localhost HTTP, per-account write grants, and `opendrive agents` install/uninstall commands.

## Development Setup

Requires **Rust** (`stable`) and **Node.js 24+**:

```bash
npm install
npm run desktop                         # Build & launch desktop UI (or VS Code F5)
cargo run -p opendrive-app --locked     # Run directly with Cargo
npm run test:gate                       # Format, lint, scripts, and >=95% coverage
```

## Roadmap

Planned **Multi-Cloud Provider Support** extends the storage and sync abstraction beyond Google Drive once its file and folder workflows stabilize.

## Docs

[Building](docs/building.md) · [Connect Account Guide](docs/connect-account-guide.md) · [Architecture](docs/architecture.md) · [Roadmap](docs/ROADMAP.md) · [OAuth](docs/oauth-setup.md) · [Status](docs/M0-checklist.md) · [Next](docs/NEXT.md) · [Design](DESIGN.md)

## License

MIT
