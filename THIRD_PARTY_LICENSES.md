# Third-party licenses

This plugin is built against the OpenIDEA plugin SDK and standard Rust crates.
The compiled `dist/plugin.wasm` statically links code from these dependencies.

| Component | License | Source |
|---|---|---|
| `openidea-plugin` (OpenIDEA Rust SDK) | Apache-2.0 | https://github.com/l0ng-ai/openidea |
| `serde` | MIT OR Apache-2.0 | https://github.com/serde-rs/serde |
| `serde_json` | MIT OR Apache-2.0 | https://github.com/serde-rs/json |
| `wit-bindgen` | Apache-2.0 WITH LLVM-exception | https://github.com/bytecodealliance/wit-bindgen |

OpenIDEA's `NOTICE` states that certain JetBrains-derived icon assets and trademarks are not redistributed under Apache-2.0. This plugin does not use any JetBrains / IntelliJ icon or trademark; its icon (`icons/to-json.svg`) is original work.

See `Cargo.lock` for the exact dependency graph and versions.
