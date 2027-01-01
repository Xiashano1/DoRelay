# Building and packaging DoRelay

[Home](../README.md) · [中文首页](../README.zh-CN.md)

## Build on Windows x64

Use Rust with the MSVC target, Visual Studio C++ Build Tools and a Windows SDK (including the resource compiler for the app icon). The release workflow pins Rust 1.101.0. Python 3.11+ is needed for release verification; **end users do not need Rust, Python, npm or WiX**.

```powershell
powershell -ExecutionPolicy Bypass -File scripts/build.ps1
powershell -ExecutionPolicy Bypass -File scripts/package.ps1
```

The first command runs the core tests, builds the native desktop and MCP executables, and runs a desktop self-check. The binaries land in `dist/vX.Y.Z`. The second command uses a SHA-256-pinned WiX 3.14.1 distribution to create a per-user MSI, portable ZIP, MCP-only ZIP and checksum manifest in `dist/packages-vX.Y.Z`. It verifies the allowlisted ZIP contents and the MSI's extracted payload. The source archive is produced separately from the release commit. Old local versions go under `dist/old`; a new build does not silently overwrite an existing set.

## Installation behavior

The wizard lets you choose a program directory and optional desktop shortcut. A normal per-user install defaults to `%LOCALAPPDATA%\Programs\DoRelay`. For a silent install use `msiexec /i <package.msi> /qn INSTALLFOLDER="D:\Apps\DoRelay" DESKTOP_SHORTCUT=1`; omit the extra properties on upgrade to keep preferences. Stop the existing tray host and disconnect MCP before replacing running executables.

Installation does not put your task database in the program folder. Uninstall keeps data by default. The interactive installer only removes active user data when explicitly selected and confirmed after uninstall. Silent uninstalls and upgrades do not invoke the removal helper. Independent backups remain.

## Test with fixtures, not your personal database

```powershell
cargo test --locked --release --workspace
python scripts/smoke_mcp.py
python scripts/agent_onboarding.py
python scripts/compat_mcp.py
```

These MCP checks use isolated synthetic data. Use `dorelay.exe --demo` for a disposable in-memory workspace. The desktop's native `--preview <file.ppm>` path renders synthetic UI; it can be combined with view options such as `--preview-habits`, `--preview-week` or `--preview-settings`. Never take a release screenshot from a personal profile.

## Release integrity

The GitHub workflow builds from a version-matched tag on a clean Windows runner. Before publishing it tests the workspace and MCP, installs and uninstalls the MSI on the disposable runner, checks the package allowlist and license notices, and retrieves the draft's assets to compare their SHA-256 hashes to the build outputs.

- `python scripts/release_guard.py tree :index` inspects the exact candidate Git index; `tree HEAD` inspects a commit. This complements manual review of source, CI inputs, screenshot **pixels**, author metadata and unpublished history.
- `python scripts/release_guard.py packages dist/packages-vX.Y.Z` checks the final downloads and manifest. If local builds contain private compiler paths, do not upload them. The release uses clean hosted builds, not developer-machine binaries.
- The corresponding-source ZIP contains source from the release commit, Cargo.lock, build scripts and locked vendored dependencies. Its `.cargo/config.toml` uses the included vendor directory. With Rust/MSVC/Windows SDK and Python already installed, set `$env:CARGO_NET_OFFLINE='true'` and run the build script from the extracted archive. Toolchains and system libraries are not bundled.

The app and archive preserve [DoRelay's licenses](../LICENSE.md) and [third-party notices](../THIRD_PARTY.md). Dependency source and system fonts are not relicensed as DoRelay code.
