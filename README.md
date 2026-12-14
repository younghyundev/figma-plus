# Canvas Preview

Unofficial macOS prototype for checking the Figma web editor in Tauri 2 and WKWebView. The system supplies WebKit. No Electron runtime, Figma assets, account data or editor code are bundled.

## Run locally

Install Xcode Command Line Tools and a current Rust toolchain with Cargo. Run these commands at the repository root.

```sh
cargo run --release --locked
cargo run --release --locked -- 'https://www.figma.com/files/'
sh package.sh
open 'target/release/Canvas Preview.app'
```

The optional argument accepts a Figma HTTPS link, including a design file. The script creates an ad hoc signed app for local testing only. It is not notarized.

## Compatibility check

Run `cargo run --release --locked -- --probe` for three samples after a page load. Probe mode briefly changes the page title to transmit six flags. Logs omit file links, document titles and credentials. The flags report WebAssembly availability, WebGL 2 context creation, navigator.gpu presence, a login indicator, a large visible-size canvas and an editor URL pattern. These are heuristics. Verify rendering and interaction manually.

On the initial Apple Silicon test, the Figma login screen loaded. WebAssembly and WebGL 2 were available. The WebGPU API was absent. Authenticated editing, GPU performance, memory savings and compatibility with local fonts are unverified.

Navigation is limited to HTTPS on figma.com and www.figma.com. This does not filter page subresources. Popups and external identity providers are blocked, so SSO may fail. No Tauri commands or native permissions are granted to remote pages. WKWebView can retain its own session between launches. The app does not import desktop sessions.

For an editor smoke test, sign in using an available first-party flow and open a disposable design. Check zoom, pan, text input including Korean, undo, copy and paste, then reload and verify persistence. Avoid editing shared work during testing.

## Verification

```sh
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
sh package.sh
```
