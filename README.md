# figma-plus

Unofficial macOS prototype for checking the Figma web editor in Tauri 2 and WKWebView. The system supplies WebKit. The local build has a customized icon. It ships without Electron, account data or editor code.

## Run locally

Install Xcode Command Line Tools and a current Rust toolchain with Cargo. Run these commands at the repository root.

```sh
cargo run --release --locked
cargo run --release --locked -- 'https://www.figma.com/files/'
sh package.sh
open 'target/release/figma-plus.app'
```

The optional argument accepts a Figma HTTPS link, including a design file. The script creates an ad hoc signed app for local testing only. It is not notarized.

## Desktop controls in 0.5

Click Home or press ⌘⇧H to see pinned tabs, open tabs and recently closed documents. Select a row to switch tabs or reopen a document. The app keeps the recently closed list in memory and clears it when you quit.

The title bar also lets you search tabs, open a copied link and create a new Files tab. Home opens over the editor so you can stay on the current page. Choose Files to return to an open file browser or open one in a new tab.

Rust manages the session and tab actions. AppKit draws the desktop controls. WKWebView still runs the Figma editor and cloud file browser.

## Native tabs

| Shortcut | Action |
| --- | --- |
| ⌘⇧A | Search tab titles, select with ↑ or ↓ and press Return |
| ⌘⌥S | Sleep a synced document now or schedule a single sleep in 15 minutes |
| ⌘⇧T | Reopen the most recently closed document or Files tab |
| ⌘⇧P | Pin or unpin the current tab (★) |
| ⌘⇧M | Show web content process memory by tab |
| ⌘T | Open the files page in a new tab |
| ⌘W | Close the current tab |
| ⌘1 through ⌘9 | Select a tab by its position in the macOS tab bar |
| Control Tab or Control Shift Tab | Move forward or backward |
| ⌘⇧O | Open a copied Figma HTTPS link in a new tab |

Each native tab shows its WebContent RAM footprint in MiB on the right, refreshed every five seconds. A dash means no measurement is available. Tabs sharing one process show the same footprint. Use ⌘⇧M for the deduplicated total.
The Tabs menu exposes the shortcuts. When opening a copied link, reopening a closed tab or handling a new window request, the app first looks for the same file ID and editor type. It focuses the existing tab without changing its selection, even when the new link points to a different node. Design and older file links match. Prototypes stay separate. Navigation inside the same Figma web page is unchanged. Links clicked outside the app still use the system defaults.

Every 15 seconds the app checks up to eight open tabs, prioritizing the focused tab and then pins. Unchanged snapshots skip disk access. It stores canonical document URLs containing file IDs in a user-only file at `~/Library/Application Support/dev.younghyun.canvaspreview/tabs.txt`. Names, fragments and query strings are omitted. Other locations restore as Files. Treat file IDs as private. Closing the last window can leave the last snapshot for the next launch. Restoring a session does not preserve tab order, zoom, selection or unsynced edits.

At startup only the first page loads immediately. Select a numbered placeholder to load its document. Pins survive session restore and prevent sleep. You can still close pinned tabs. The last 12 closed document or Files URLs are kept in memory until quit, using the same sanitized URLs as restore. Confirm sync in Figma before closing a tab. Probe mode skips session loading and saving.

Search matches visible titles in the current session. Restored placeholders have numbered names until loaded. Tab markers identify Design (◆), FigJam (✳), Slides (▤), presentation (▶) and pending sleep (◷).

## Memory and sleep

**Tabs → Toggle Menu Bar RAM** shows the measured WebContent total in the macOS menu bar. This setting persists. The sum includes shared processes once and excludes unavailable readings.

**Tabs → Sleep Document Tab** also works by right-clicking the RAM label. Confirm that Figma has synced first. The app cannot verify sync. The command requires another tab in the same window and switches to it. Choose immediate sleep or a one-time 15-minute timer. Returning to the document, pinning it or changing its URL cancels the timer. The RAM menu on a scheduled tab cancels the timer. Timers do not persist. Sleeping unloads the page and selecting it again reloads the canonical file URL. Unsynced edits, selection, zoom and undo state may be lost.

In **Tabs → Memory Limit**, choose Off (default), 2, 4 or 8 GiB. The app checks hidden, unpinned Files pages every 30 seconds when enabled. They sleep after 15 minutes of inactivity, or after one minute if the measured total exceeds the limit. The limit is advisory. The app never unloads a design editor to meet it. The setting is stored in budget.txt beside the tab snapshot.

**Tabs → Sleep Inactive Files Tabs** immediately navigates eligible pages to a blank page, even with automatic sleep off. Selecting a sleeping tab returns to Files home. Folder selection, search filters and in-progress Files page actions may be lost. Pin tabs during imports. WebKit may retain memory after navigation.

**Tabs → Tab Memory** reads the main WebContent process footprint for each tab, including any measurable sleeping processes. Shared processes count once. The measurement excludes the app host, GPU, network services and any unavailable processes. It uses a private WKWebView selector guarded by a runtime availability check. This may stop working on other macOS versions and is unsuitable for App Store distribution. No diagnostics are sent to a server.

For a repeatable check, run the smoke test below. It uses temporary sessions, opens two Files pages plus a deferred tab, samples process memory three times and checks close history. It does not measure authenticated editor performance. For comparative tests use identical documents, tab counts, zoom and idle intervals and compare whole-app footprints separately.

## Compatibility check

Run `cargo run --release --locked -- --probe` for three samples after a page load. Probe mode briefly changes the page title to transmit six flags. Logs omit file links, document titles and credentials. The flags report WebAssembly availability, WebGL 2 context creation, navigator.gpu presence, a login indicator, a large visible-size canvas and an editor URL pattern. These are heuristics. Verify rendering and interaction manually.

On the initial Apple Silicon test, the Figma login screen loaded. WebAssembly and WebGL 2 were available. The WebGPU API was absent. A user confirmed sign-in on the prototype. Authenticated edits, GPU performance, memory savings and compatibility with local fonts require separate checks.

Navigation is limited to HTTPS on figma.com and www.figma.com. This does not filter page subresources. Other popups and external identity providers are blocked, so SSO may fail. No Tauri commands or native permissions are granted to remote pages. WKWebView can retain its own session between launches. The app does not import desktop sessions.

For an editor smoke test, sign in using an available first-party flow and open a disposable design. Check zoom, pan, text input including Korean, undo, copy and paste, then reload and verify persistence. Avoid editing shared work during testing.

## Verification

```sh
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
sh package.sh
target/release/figma-plus --smoke-test
```
