# Dependency notices

DoRelay source is licensed per module as documented in README. Dependencies retain their original licenses. This is a public source preview. Before public distribution, regenerate notices from the exact Cargo.lock and enabled features (including transitive crates, generated assets and fonts) and provide the matching complete source for the desktop binary.

| Component | Chosen / upstream terms | Source |
|---|---|---|
| Slint runtime and tools | GPL-3.0-only option for the combined desktop application | https://github.com/slint-ui/slint |
| FemtoVG / glow (optional native OpenGL renderer) | FemtoVG: MIT OR Apache-2.0; glow: MIT OR Apache-2.0 OR Zlib | https://github.com/femtovg/femtovg |
| rusqlite / libsqlite3-sys | MIT | https://github.com/rusqlite/rusqlite |
| SQLite library | Public domain | https://sqlite.org/copyright.html |
| rmcp 0.8.5 | MIT (this locked SDK release; the DoRelay adapter itself is Apache-2.0) | https://github.com/modelcontextprotocol/rust-sdk |
| Tokio | MIT | https://github.com/tokio-rs/tokio |
| tray-icon / muda | MIT OR Apache-2.0 | https://github.com/tauri-apps/tray-icon |
| windows-sys | MIT OR Apache-2.0 | https://github.com/microsoft/windows-rs |
| chrono | MIT OR Apache-2.0 | https://github.com/chronotope/chrono |
| serde, serde_json | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| anyhow | MIT OR Apache-2.0 | https://github.com/dtolnay/anyhow |

UI uses fonts installed on the system and a locally generated app mark. Microsoft YaHei is referenced by font-family; no copy of that font is bundled.
