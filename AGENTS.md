# Repository guidance

## Layout

This repository provides a Rust NIF parser and Bevy-based viewer, a native application,
a JavaScript web host, and a Blazor NuGet wrapper. See `README.md` for usage and
`docs/nif-format-spec.md` for format notes. Read scoped `AGENTS.md` files before
changing the library, its tests, or the Blazor package.

- `nif-scene`: NIF parsing, dependency sessions, NIF → Bevy mesh/image/material conversion,
  `BethesdaMaterial` and its embedded WESL shader, native data-folder resolution. See its
  scoped `AGENTS.md` and `tests/AGENTS.md`.
- `nif-viewer-bevy`: Bevy plugin with camera navigation, light, light box, control panel, load
  status, capture, `ViewerHandle` commands/status, and a headless viewer for tests.
- `nif-viewer-lib`: entry points only (native `run`, WASM exports) orchestrating the crates above.
- `nif-viewer-app`: native application host.
- `nif-viewer-webapp`: JavaScript/web bundler host.
- `nif-viewer-blazor/NifViewer.Blazor`: C#/Razor wrapper and packaged static web assets.

Keep window, camera and browser code out of `nif-scene`, and parsing/conversion logic out
of `nif-viewer-bevy` and `nif-viewer-lib`. All crates must use the same Bevy version, and
the direct `wgpu` dependency must match the one Bevy uses. Record NuGet-visible API changes
in `nif-viewer-blazor/NifViewer.Blazor/CHANGELOG.md`.

## Working rules

- Preserve native and browser/WASM consumers. Keep platform-specific dependencies and
  filesystem/browser access behind the existing target-specific boundaries.
- Follow existing Rust edition, manifests, `.editorconfig`, and formatting conventions.
  Do not upgrade the edition, toolchain, or dependencies incidentally.
- Fix compiler and Clippy diagnostics rather than suppressing them to pass checks.
- Use braces for C# control-flow bodies, including single-line statements.
- Preserve existing user changes. Commit, push, or publish to a remote registry only
  when requested. A task-specific safety commit is not blanket permission to commit.
- Do not commit proprietary game assets, extracted resources, screenshots, or build
  outputs. Use generated fixtures and opt-in local asset checks.
- Distinguish successful parsing, dependency resolution, and actual rendering in reports.
  A parser returning a scene does not prove that geometry appeared correctly on screen.

## Verification

Run affected tests during development. For shared Rust changes, use:

```shell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

`nif-viewer-lib/tests/regression.rs` holds pixel baselines for the renderer; change
them only for intended visual changes and say so. For browser-facing changes, run
`nif-viewer-webapp/scripts/webgpu-smoke.mjs` against a built `dist/` when a WebGPU
browser is available.

For browser-facing Rust changes, also build from `nif-viewer-lib`:

```shell
wasm-pack build --release --target web --out-dir pkg-web
```

Use `.cargo/config.toml`'s target-specific flags. Global `RUSTFLAGS` or
`CARGO_ENCODED_RUSTFLAGS` can override these and accidentally select WASM settings
for native compilation. Check the environment when native/WASM builds disagree.
Use the SDK specified by `global.json` for .NET work; report unavailable tooling
or SDK fallback accurately. See the Blazor guidance for packing and downstream checks.
