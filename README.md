<p align="center"><img src="assets/hero.png" alt="figma-plus on macOS" width="100%"></p>

# figma-plus

English | [한국어](README.ko.md)

figma-plus opens the Figma web editor in a macOS app with native tabs, memory controls and WebP exports. It uses Tauri 2 and the system WKWebView, without Electron or bundled Figma editor code.

This is an unofficial app and is not affiliated with Figma. Figma is a trademark of Figma, Inc.

## Features

- **Tabs and windows:** Pin, color and group tabs, give them aliases, preview inactive tabs and restore sessions. Turn previews off when sharing your screen. Save window arrangements as work sets. Private windows are excluded from saved sessions.
- **Memory and sleep:** See WebContent memory by tab, review its history and put documents to sleep after syncing. Set a memory limit for inactive Files tabs and receive configurable RAM warnings. Get a notification when macOS reports memory pressure.
- **Exports:** Save Figma downloads in their original format or convert PNG, JPEG and ZIP exports to WebP. Drag files from Finder onto the canvas.
- **Notifications:** Optionally receive experimental Figma notifications in macOS.
- **Updates:** Check for releases, download and verify updates in the background, then install them after you confirm. See what changed after an update.

## Install

1. Download the Universal DMG from [Releases](https://github.com/younghyundev/figma-plus/releases). It supports Apple Silicon and Intel Macs running macOS 12 or later.
2. Open the DMG and drag `figma-plus.app` to Applications. Eject the disk image, open the app and sign in to Figma.
3. Verify the download against the release's `SHA256SUMS.txt`. The app has no Developer ID signature or Apple notarization. If macOS cannot verify the developer, check the source and follow [Apple's instructions](https://support.apple.com/en-us/102445) only if you trust it.

To open `figma://` links in this app, choose **figma-plus → Make figma-plus the Default Figma App**. Use **Restore Figma Desktop as Default** in the same menu to reverse this.

## Tips

### Tabs and windows

Open Home with ⌘O to see pinned tabs, open tabs, work sets and recently closed items. Home opens over the editor. Use Files to return to a file browser or open one in a new tab.

| Shortcut | Action |
| --- | --- |
| ⌘⇧N | New window with Home |
| ⌘⇧A | Find a tab; use arrow keys and Return to select it |
| ⌘⇧T | Reopen the last closed tab or group |
| ⌘⇧P | Pin or unpin the current tab |
| ⌘⇧M | Show tab memory |
| ⌘T / ⌘W | Open a Files tab / close the current tab |
| ⌘1–⌘9 | Select a tab by position |
| Control Tab / Control Shift Tab | Move between tabs |
| ⌘⇧O | Open a copied Figma HTTPS link |

Hover over an inactive tab for its last screen, original name and memory or sleep status. **Tabs → Tab Previews** is on by default. Turn it off when sharing your screen to clear captured previews and stop new captures; the standard tooltip remains. Turning it on resumes captures. Right-click a tab to pin, move, reload, sleep or close it, copy its link, open it in a browser or the official Figma app, change its color or set an alias. Aliases last until the tab closes or the app quits. Shift-click unpinned tabs to select several and group or color them. Click a group name to collapse it; drag the name to move the group between windows. Deleting a group closes its tabs; reopen it from Home or with ⌘⇧T.

Choose **Tabs → Work Sets → Save Windows…** to save up to 20 arrangements. Opening a set adds windows without closing your current ones; already open files are skipped. Private windows and aliases are excluded. Restored tabs load on selection, and window positions, tab order, pins, colors and groups are saved. Zoom, selection and unsynced edits are not restored.

The app tries to reuse an open document when opening a link. A link to a different node may reload it. External links follow system defaults. If a renderer crashes, use the crash screen to reload or close the tab; reloading may lose unsynced work.

### Memory and sleep

Tab RAM readings refresh every five seconds. Shared WebContent processes show the same value; the total counts each process once and excludes the app, GPU and network services. A document reaches the default 3 GiB warning threshold when its reading turns orange and macOS sends a notification. **Tabs → RAM Warning** changes the threshold or turns warnings off. Open tab memory with ⌘⇧M and choose **View History…** for up to 24 hours of readings. When macOS reports memory pressure, the app can notify you of the heaviest eligible document tab and its RAM use. It sends one notification per pressure episode only if macOS notifications are already allowed. **Sleep** opens the deep sleep confirmation; clicking the notification opens the tab. Pinned, sleeping and scheduled tabs are excluded.

To sleep a document, keep another tab open in the window and choose **Deep Sleep…** from its context menu. Choose immediate sleep or a 15-minute timer. Selecting or pinning the tab cancels the timer. Select a sleeping tab or choose **Wake Tab** to reload it. Confirm that Figma has synced first: the app cannot verify sync, and sleep or reload can lose unsynced edits, zoom, selection and undo history. Figma's unsaved-changes warning may not always appear.

**Tabs → Memory Limit…** controls automatic sleep for hidden, unpinned Files tabs; it is off by default and never unloads a design editor. **Sleep Inactive Files Tabs** sleeps eligible Files tabs immediately. Waking one returns to Files home, so folder selection, filters and work in progress may be lost. Pin tabs during imports. **Toggle Menu Bar RAM** shows the measured total in the menu bar.

### Exports and downloads

Downloads first enter a private temporary folder, then a save sheet lets you choose a destination. For PNG, JPEG and ZIP exports, select **Original** or **WebP** under **Format:**. PNG conversion is lossless; JPEG uses quality 90. Images are limited to 16,383 pixels per side. Non-sRGB RGB profiles are preserved. The [WebP license notices](WebP-LICENSE.txt) are included with the app.

ZIP conversion preserves paths and entry order, renames collisions and leaves other files unchanged. The app reports images it could not convert. It saves the original ZIP if the archive cannot be read, contains no convertible images, duplicate paths or symlinks, or exceeds 10,000 entries, 512 MiB per entry or 2 GiB uncompressed. Closing a tab or a renderer crash during a transfer discards the unfinished download and shows an alert.

### Notifications and updates

Enable **figma-plus → Receive Figma Notifications (Experimental)** and allow macOS notifications. It is off by default. The adjacent menu item shows connection status; unread notifications add a Dock dot and clicking one opens its link. The connection uses your Figma session and pauses while the official app is running or only private windows are open. Figma may change its private notification channel.

The app checks for updates at launch and every three hours without opening a window. It verifies the feed signature before downloading the DMG in the background and checks its SHA-256. When it is ready, **Update** appears in the tab bar. Click it to choose **Install and Restart**. The cache keeps the latest verified DMG. After an update, the bundled release notes open again on each launch until you close them. Choose **Help → What’s New** to see them again without a network connection. First installations do not show them automatically; the menu is disabled if notes are unavailable.

Choose **figma-plus → Check for Updates…** to fetch the feed again. If downloading or verification fails, open the release page and download the DMG. The app watches Downloads for 30 minutes and may request access; you can also use **Choose DMG…**. If the feed signature is missing or invalid, install from the release page manually. Before installation, the app checks the signature, SHA-256, bundle ID and version. Canceling quit cancels installation. The app is replaced when it actually exits. If replacement fails, the old app remains and reports the error at the next launch. The DMG remains.

The app remembers the highest signed version it has seen and ignores older feeds. If a newer release is removed, affected apps will wait for a newer version. Versions 0.25.0 and earlier do not verify signatures. Versions 0.24.0 and earlier use the unchanged Gist feed; versions 0.15.0 and earlier need one manual installation.

**View → Interface Scale** changes web content from 25% to 500% across all windows, including private windows. Use ⇧⌘⌥=, ⇧⌘⌥− or ⇧⌘⌥0 to enlarge, shrink or reset. The native tab bar stays the same size. If needed, use **Help → Troubleshooting → Reload All Tabs** after syncing. This clears WebKit HTTP caches and reloads live tabs, but preserves cookies and local storage. Unsynced edits may be lost; sleeping and pending restore tabs stay unloaded.

## Privacy and data

WKWebView retains its own login session; the app does not import the official app's session or ship account data. Navigation is restricted to HTTPS on `figma.com` and `www.figma.com`; external identity providers and other popups are blocked, so SSO may fail. This does not filter page subresources.

Session data lives in `~/Library/Application Support/dev.younghyun.canvaspreview/`. `tabs.txt` stores sanitized document URLs with file IDs, window geometry, tab colors and groups; `closed.txt` stores the last 12 closed items. `worksets.json` stores set names and file IDs. Treat file IDs as private. Private tabs are excluded. Export preferences and the memory limit are also stored locally. App defaults also store the last launched version and whether tab previews are disabled. Tab previews and memory history stay in memory only and disappear when the app quits. Notification history is not saved by the app, though macOS may retain delivered notifications.

Each update check sends an anonymous GET to the [release feed](https://github.com/younghyundev/figma-plus/releases/latest/download/latest.json), without cookies, account details, device ID or installed version. DMG downloads also send no cookies or account details and are cached in `~/Library/Caches/dev.younghyun.canvaspreview/Updates/`. Version comparison happens locally. No diagnostics are sent to a server.

## Development

Install Xcode Command Line Tools and Rust through rustup. `rust-toolchain.toml` pins Rust 1.100.1, clippy and rustfmt. From the repository root:

```sh
cargo run --release --locked
cargo run --release --locked -- 'https://www.figma.com/files/'
sh package.sh
open 'target/release/figma-plus.app'
```

The optional argument is a Figma HTTPS link. `package.sh` builds for macOS 12 or later and ad hoc signs the app for local testing. If `release-notes/<version>.md` exists, it includes the notes in the app. Notes must be at most 64 KiB and 2,000 lines. Rust manages sessions and tab actions; AppKit draws native controls; WKWebView runs Figma.

Run `cargo run --release --locked -- --probe` for a heuristic compatibility check after page load. It reports WebAssembly, WebGL 2, WebGPU, login, canvas and editor URL indicators, not rendering correctness. Verify interactions manually with a disposable design. External SSO can fail, and authenticated editing, GPU performance and local fonts require separate testing. The private WKWebView memory selector may stop working across macOS versions and is unsuitable for App Store distribution.

Run `sh release.sh` to build a Universal DMG and checksum in `target/dist/<tag>/`. The script installs the other Rust target if needed and runs smoke tests where the host can execute each architecture; Intel tests on Apple Silicon need Rosetta. Add `release-notes/<version>.md` to a version bump PR and run the smoke test locally before merging.

Publishing is done only on the maintainer’s Mac. Run `sh tools/setup_update_signer.sh` there to install the signer and create its key and trusted public-key list under `~/.config/figma-plus/`, outside the repository. The non-exportable P-256 private key stays in the Secure Enclave. Put the printed public key in `src/update_signature.m`. Use `--reinstall` to rebuild the tool.

Run `sh release.sh --notes release-notes/<version>.md --publish` on that Mac. Publishing requires nonempty notes and a commit on current `origin/main`. Before building, the script checks that the commit’s public keys exactly match `trusted-update-keys` and include the signing key. Before signing, check the displayed commits, version and DMG SHA-256. Each signature requires Touch ID or the login password. The script creates a draft, uploads the DMG, `SHA256SUMS.txt` and `latest.json`, verifies the uploaded assets and then publishes it. Review an uncertain publish result before retrying.

Use `--commit <rev>`, `--skip-smoke`, `--notes <file>` or `--publish [--skip-existing]` as needed. For the unchanged Gist feed used by versions 0.24.0 and earlier, run `sh release.sh --tag vX.Y.Z --legacy-feed` to print commands, adding `--publish` to update it. This requires Gist access and Python 3. The script verifies the published latest release before updating the Gist; if that update fails, the release remains published and retry commands are printed.

To rotate keys, run `sh tools/setup_update_signer.sh <another folder>` to create a new key in a different folder, leaving the current key in its default location. Add the printed public key to both `src/update_signature.m` and `~/.config/figma-plus/trusted-update-keys`; the lists must always contain the same keys, which `release.sh` checks. Publish a version that trusts both keys, signed with the current key. Once most users have updated to that version or later, switch to the new key by moving its key file to `~/.config/figma-plus/update-signing-key.se` or setting `FP_UPDATE_KEY` to its path, and remove the old key from both lists. Secure Enclave keys cannot be moved to another Mac; create a new key on the new Mac. If the old Mac is unavailable and you cannot sign with the old key, users must manually install a version that trusts the new key once.

GitHub Actions runs PR test builds without write permissions or secrets. CI does not publish: anyone able to push to main could otherwise make CI sign that code. The release workflow also supports manual dry runs; hosted runners skip smoke tests.

CI checks formatting, clippy, tests, packaging and extension script syntax. Markdown-only pull requests are skipped; CI does not run the window- and network-dependent smoke test. Run checks locally:

```sh
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
sh package.sh
target/release/figma-plus --smoke-test
```

This is an unofficial app and is not affiliated with Figma. Figma is a trademark of Figma, Inc.
