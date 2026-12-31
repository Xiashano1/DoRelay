# Build and package DoRelay

[Home](../README.md) · [中文首页](../README.zh-CN.md)

## Requirements

Windows x64; Rust 1.101.0 (MSVC) was used for the preview, plus C++ Build Tools/Windows SDK. Python 3 is needed for notices and packaging. WiX Toolset 3.14.1 is used only to compile the MSI, not installed or required by DoRelay users. The package build uses the official portable WiX archive with a pinned SHA-256. No Node/npm is used.

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
powershell -ExecutionPolicy Bypass -File scripts/package.ps1 -BuildDir dist/v0.2.0
```

The output lives under `dist/packages-v0.2.0` and includes the per-user MSI, portable ZIP and standalone MCP ZIP, with checksums. Packaging uses a strict file allowlist, includes licenses and docs, and never reads the actual task database. The MSI installs under `%LOCALAPPDATA%\Programs\DoRelay` and does not start the app or set it to run at login; it leaves the separate data folder untouched on uninstall. Existing tray/MCP processes should be stopped before upgrading.

## Verification

```powershell
cargo test --locked --release --workspace
python scripts/smoke_mcp.py dist/v0.2.0/dorelay-mcp.exe
python scripts/agent_onboarding.py dist/v0.2.0/dorelay-mcp.exe
python scripts/compat_mcp.py dist/v0.2.0/dorelay-mcp.exe
```

The optional `scripts/windows_flow.py` uses pywin32 and psutil and creates a separate non-activated Windows desktop, with a temporary database. The preview executable supports `--preview output.ppm` and options such as `--preview-dark`, `--preview-week`, `--preview-month`, `--preview-year` and `--preview-settings`. Demo screenshots contain generated fixture tasks only.

The release workflow runs on hosted Windows for a version tag; it verifies the version, compiles, tests, packages, extracts the MSI for file verification, creates a complete source archive and publishes the matching version after success.

## Corresponding source archive

The binary release includes a separate `DoRelay-<version>-corresponding-source.zip` with the tagged source tree, Cargo.lock, build/installer scripts, and vendored Rust source including original dependency notices. Its `.cargo/config.toml` redirects crates.io to the included `vendor` folder. Extract the full archive and run the build command with `$env:CARGO_NET_OFFLINE='true'` if Rust/MSVC/Python are already installed. Toolchains and system libraries are not bundled. The source archive contains original dependency sources and must not be relicensed as DoRelay code.

The distributable itself includes the GPL-3.0-only desktop license, Apache-2.0 independent modules' license, third-party notices, and a link to the release source. No system font files are bundled. See [LICENSE.md](../LICENSE.md) and [THIRD_PARTY.md](../THIRD_PARTY.md).
