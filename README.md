# figma-plus

Unofficial macOS prototype for checking the Figma web editor in Tauri 2 and WKWebView. The system supplies WebKit. The app uses the [figma-plus icon](assets/icon.png). It ships without Electron, account data or editor code.

## Run locally

Install Xcode Command Line Tools and Rust with Cargo through rustup. The `rust-toolchain.toml` file pins Rust 1.100.1, clippy and rustfmt. rustup selects the toolchain automatically. Run these commands at the repository root.

```sh
cargo run --release --locked
cargo run --release --locked -- 'https://www.figma.com/files/'
sh package.sh
open 'target/release/figma-plus.app'
```

The optional argument accepts a Figma HTTPS link, including a design file. The script builds for macOS 12.0 or later and sets the same minimum version in Info.plist. It creates an ad hoc signed app for local testing only. The app is not notarized.

## Desktop controls in 0.5

Click Home or press ⌘O to see pinned tabs, open tabs and recently closed documents. Select a row to switch tabs or reopen a document. The recently closed list persists between launches.

The title bar also lets you search tabs, open a copied link and create a new Files tab. Home opens over the editor so you can stay on the current page. Choose Files to return to an open file browser or open one in a new tab.

Rust manages the session and tab actions. AppKit draws the desktop controls. WKWebView still runs the Figma editor and cloud file browser.

## Experimental Figma notifications

Choose **figma-plus → Receive Figma Notifications (Experimental)** and allow macOS notifications. This setting is off by default. The next menu item shows the connection status. An unread notification adds a dot to the Dock icon. Click a notification to open its link.

The connection uses your regular Figma login session and pauses while the official Figma app is running or only private windows are open. Figma can change its private notification channel at any time. figma-plus keeps recent notification IDs in memory and saves no notification history to disk. macOS may retain delivered notifications in Notification Center.

## Updates and troubleshooting

Choose **figma-plus → Check for Updates…** to check manually. At launch and every three hours, figma-plus sends one anonymous GET request to the [public Gist](https://gist.githubusercontent.com/younghyundev/dccabcf435a9e483e03e26d148132b39/raw/latest.json). It sends no cookies, account details, device ID or installed version. The app compares versions locally. Automatic checks show no alerts. If you’re using 0.15.0 or earlier, install the next version manually once.

Click **Update** in the tab bar. macOS may ask for access to Downloads. If the DMG isn’t there yet, choose **Open download page** and sign in to GitHub with an account that can access the private repository. Download the DMG. The app watches Downloads for 30 minutes. If you saved the file elsewhere, click **Update** and choose **Choose DMG…**.

Choose **Install and Restart** to update the copy you’re running. The app checks the DMG’s SHA-256 against the feed, verifies the bundle ID and version, then removes the quarantine attribute from the new app copy. Canceling quit cancels the installation. The old version goes to the Trash and the DMG stays where you saved it. If the feed has no valid checksum, install manually.

**View → Interface Scale** changes the size of web content in every window, including private windows. Press ⇧⌘⌥= to enlarge it, ⇧⌘⌥− to shrink it or ⇧⌘⌥0 to reset it to 100%. The app remembers the setting (25% to 500%). The native tab bar stays the same size.

Choose **Help → Troubleshooting → Reload All Tabs** after Figma finishes syncing. Unsynced edits may be lost. Once you confirm, the app clears WebKit’s memory and disk HTTP caches and reloads up to two tabs at a time across all windows, starting with the selected tabs. This includes Home, the new file chooser and crashed tabs. Sleeping tabs and tabs waiting to restore stay unloaded. Cookies and local storage are preserved.

## Native tabs

| Shortcut | Action |
| --- | --- |
| ⌘O | Open Home |
| ⌘⇧N | Open a new window with Home |
| ⌘⇧A | Search tab titles, select with ↑ or ↓ and press Return |
| ⌘⇧T | Reopen the last closed document, Files tab or tab group |
| ⌘⇧P | Pin or unpin the current tab (★) |
| ⌘⇧M | Show web content process memory by tab |
| ⌘T | Open the files page in a new tab |
| ⌘W | Close the current tab |
| ⌘1 through ⌘9 | Select a tab by its position in the macOS tab bar |
| Control Tab or Control Shift Tab | Move forward or backward |
| ⌘⇧O | Open a copied Figma HTTPS link |

Hover over an inactive tab to see its last screen, file name, alias and memory or sleep status. If the tab has crashed, the preview says so. Until a snapshot is available, you’ll see **No preview**. The app keeps up to 40 snapshots in memory across all windows, including private windows. It never saves them to disk. Closing a tab clears its snapshot.

Right-click an unpinned tab and choose **Add to Tab Group → New Tab Group** or pick an existing group. To group several tabs, click the first tab, then Shift-click each additional unpinned tab. Shift-click a selected tab to deselect it. Right-click any selected tab and choose a new or existing group. Click a tab without Shift or click an empty part of the tab bar to clear the selection.

Right-click a tab and choose **Tab Color** (탭 색상). Pick one of eight colors or choose **None** to clear it. Shift-click additional tabs, then right-click any selected tab and choose **Tab Color** to color them all. Right-clicking an unselected tab clears the selection and lets you color only that tab. Pinned tabs can have colors too. Each tab keeps its color when you move it between groups or windows.

Choose **Set Alias…** (별칭 지정…) to give just the tab you right-clicked a name of up to 100 characters. The alias appears on the tab, in Find Tab (⌘⇧A) and in the Dock menu. Hover over the tab to see the original file name. Choose **Clear Alias** (별칭 지우기) or leave the field blank to remove it. Moving the tab between windows or groups keeps the alias. Closing the tab or restarting the app clears it, even if you reopen the tab with ⌘⇧T.

Click the group name to collapse or expand it. Right-click the name to rename the group, change its color or choose **Ungroup** to keep the tabs open. **Delete group** closes the tabs together. Press ⌘⇧T or select the group in Home to reopen it.

Drag the group name along the tab bar to move all its tabs together, even when the group is collapsed. Drag it out of the bar to open the group in a new window, or drop it on another window’s tab bar to append it there.

Each native tab shows its WebContent RAM footprint in MiB on the right, refreshed every five seconds. A dash means no measurement is available. Tabs sharing one process show the same footprint. Use ⌘⇧M for the deduplicated total.

When a document uses 3 GiB or more, its RAM reading turns orange and macOS sends one notification. Click the notification to select the tab, or choose **Sleep** to open the same sync confirmation as **Deep Sleep…**. Tabs that share a process share one notification. You’ll get another only if usage drops below the threshold and reaches it again. Choose **Tabs → RAM Warning** to set the threshold to 2, 3, 4 or 6 GiB or turn warnings off. The app remembers your choice.

Press ⌘⇧M and choose **View History…** to see each document’s current, peak and average RAM usage over the last 24 hours. Each bar shows the peak for a 10-minute period. A gap means there were no readings during that period. The app keeps the 200 most recently measured documents. Reopening one continues its history. The app keeps this history in memory only until you quit and never writes it to disk.

The Tabs menu exposes the shortcuts. Back and Forward remain in the menu without shortcuts. New Window is also available from the Dock menu. Use the Dock menu to switch to any open tab, including tabs in private windows and collapsed groups. If you have several windows open, look under the active tab’s title for each window. **Recently Closed** lists the same tabs and groups as Home. When opening a copied link, reopening a closed tab or handling a new window request, the app first looks for the same file ID and editor type. If the file is already open, the app switches to its tab. A link to a different node reloads the tab to jump to that node. This can take a few seconds. If Figma warns about unsaved changes, the app shows the tab without reloading it. Design and older file links match. Prototypes stay separate. Navigation inside the same Figma web page is unchanged. Links clicked outside the app still use the system defaults.

Right-click a document tab for Pin Tab or Unpin Tab, Move Tab to New Window, Move Tab to Window › {title}, Deep Sleep… or Wake Tab or Cancel Sleep Timer, Reopen Closed Tab, Close Tab, Copy Link (⌘L), Copy Link with Title, Reload, Tab Color, Set Alias…, Clear Alias (if set), Open in Browser, Open in Figma App, Close Other Tabs and Close All Tabs. Move Tab to New Window appears when the window has more than one tab. Move Tab to Window appears for each other window. Copy Link, Copy Link with Title and Open in Browser appear for shareable addresses. Reload appears when the webview is live. Both copy commands exclude the `viewport` parameter. Copy Link with Title pastes the file name as a link in rich text and as `[title](URL)` in plain text. If the link points to a layer and the tab can read its name, the title is `File name – Layer name`. Open in Browser adds `skip_desktop_redirect=1` and opens the link in the default browser. Open in Figma App appears for document tabs when the official Figma desktop app is installed. It checks the app signature before opening the document there and leaves the figma-plus tab open. It removes `viewport` and keeps the other query parameters. If opening fails, the app shows an alert or sounds a warning. Close Other Tabs keeps that tab and pinned tabs. Close All Tabs keeps pinned tabs and Home. Right-click Home for Copy Link, Reload and Close Other Tabs.

Every 15 seconds the app checks up to eight open tabs across all windows, prioritizing the focused tab and then pins. Unchanged snapshots skip disk access. It stores canonical document URLs containing file IDs in a user-only file at `~/Library/Application Support/dev.younghyun.canvaspreview/tabs.txt`. For colored tabs, a separate line such as `+red` comes immediately before the tab’s entry. Older versions skip the color line and restore the tab. Each window header records its position and size. For grouped tabs, `tabs.txt` also stores the group ID, name, color and whether the group is collapsed. Window titles, document names, fragments and query strings are omitted. Other locations restore as Files. Treat file IDs as private. Closing the last window can leave the last snapshot for the next launch. The app restores windows with their saved position, size and tab order. If a saved position does not sufficiently overlap a current screen, the window opens at a default position. Older `tabs.txt` files are supported. Restoring a session does not preserve zoom, selection or unsynced edits.

At startup only the first page in the first window loads immediately. Other windows open behind it with their first tab selected as a placeholder. That tab loads when its window first comes to the front. Select another numbered placeholder to load its document. Pins survive session restore and prevent sleep. You can still close pinned tabs. The user-only file `closed.txt` beside `tabs.txt` keeps the last 12 closed items. A deleted group counts as one item. Only the sanitized addresses are saved. Reopening a tab with ⌘⇧T or Home restores its color until you quit the app. If you reopen a group after restarting the app, it gets a default name and color. Private tabs are excluded. After a restart, entries without a known title show the editor type and a short file key, such as Design · AbC12…. The title returns when you reopen the document. Confirm sync in Figma before closing a tab. Probe mode skips session loading and saving.

Search matches visible titles in the current session. Restored placeholders have numbered names until loaded. Tab markers identify Design (◆), FigJam (✳), Slides (▤), presentation (▶) and pending sleep (◷).

If Figma asks you to stay on the page because of unsaved changes, figma-plus asks before closing a tab or window, quitting or reloading a single tab. If you cancel a window close, tabs that already passed the check may be asleep. Select one to reopen it.

figma-plus checks again just before putting a tab to sleep and keeps it open if Figma asks you to stay or the check fails. The app cannot read Figma’s save status directly. If Figma or WebKit skips the warning, unsynced edits can still be lost.

## Work sets

Choose **Tabs → Work Sets → Save Windows…** to save all regular windows under one name. Each set keeps window positions and sizes, tab order, pins, tab colors and each group’s name, color and collapsed state. Private windows and aliases are excluded. Other locations reopen as Files.

Choose a set in **Tabs → Work Sets** or Home to open it in new windows. Your current windows stay open. If a file is already open in a regular window, the app skips it and switches to the first matching tab at the end. Only the first window loads immediately. Bring another window forward or select a tab to load it.

You can save up to 20 sets. Use **Rename** or **Delete** in the same menu to manage them. The user-only file `~/Library/Application Support/dev.younghyun.canvaspreview/worksets.json` contains set names and file IDs.

## Memory and sleep

**Tabs → Toggle Menu Bar RAM** shows the measured WebContent total in the macOS menu bar. This setting persists. The sum includes shared processes once and excludes unavailable readings.

Choose **Tabs → Deep Sleep Document…** or right-click a document tab and choose **Deep Sleep…**. Keep another tab open in the same window. Confirm that Figma has synced your edits before continuing. The app cannot verify sync. Deep sleep closes the webview, so you may lose unsynced edits, selection, zoom and undo history.

Choose immediate sleep or a one-time 15-minute timer. Returning to the document or pinning it cancels the timer. The app checks the URL before sleeping. To cancel manually, right-click the tab and choose **Cancel Sleep Timer**. Timers expire when you quit.

A sleeping tab keeps its title and position and shows ◌ in place of RAM usage. Select it or choose **Wake Tab** to reload the document link. The full link stays in memory for this session only. After a restart, the app restores the canonical file URL and creates the webview when you select the tab.

In **Tabs → Memory Limit**, choose Off (default), 2, 4 or 8 GiB. The app checks hidden, unpinned Files pages every 30 seconds when enabled. They sleep after 15 minutes of inactivity, or after one minute if the measured total exceeds the limit. The limit is advisory. The app never unloads a design editor to meet it. The setting is stored in budget.txt beside the tab snapshot.

**Tabs → Sleep Inactive Files Tabs** closes the webviews of hidden, unpinned Files pages even when automatic sleep is off. Waking a Files tab returns you to Files home. You may lose folder selection, filters and work in progress. Pin tabs during imports.

**Tabs → Tab Memory** shows the main WebContent process footprint for each loaded tab. Sleeping tabs have no webview. Shared processes count once. The total excludes the host app, GPU, network services and unavailable readings. The app checks for a private WKWebView selector before using it. This selector may stop working on other macOS versions and is unsuitable for App Store distribution. The app sends no diagnostics to a server.

The smoke test uses a temporary session to check deep sleep, tab order, keyboard wake, deferred restore and close history. It checks seven Blob downloads, including original images and WebP conversions of single images and a ZIP archive. After terminating a renderer, it checks the crash screen and reload. It samples WebContent memory without opening your documents. To compare editor performance, use the same documents, tab count, zoom and idle time in both apps. Measure whole-app performance separately for each app.

## Exports and downloads

Figma exports and downloads first go to the user-only temporary folder `$TMPDIR/figma-plus-downloads`. A save sheet attached to the document window lets you choose where to save each file. The sheet opens the last chosen folder, or Downloads the first time. The app stores the folder in the user-only `export-folder.txt` beside the tab snapshot. Cancelling leaves no file at the chosen destination.

For a PNG, JPEG or ZIP file, choose **Original** or **WebP** from the **Format** menu in the save sheet. For single images, changing the format updates the extension and keeps the name you typed. ZIP files keep the .zip extension. The app remembers your choice in `export-format.txt` beside the folder setting. Private windows always start with Original and leave that preference unchanged.

WebP uses lossless compression for PNGs, including transparency, and quality 90 for JPEGs. The app embeds non-sRGB RGB profiles such as Display P3. It omits the profile for sRGB and untagged images. Each side must be at most 16,383 pixels. Choose **Original** to save the file unchanged. The app bundle includes the [WebP license notices](WebP-LICENSE.txt).

For ZIP files, **WebP** creates a new archive with the same folder paths and entry order. It converts PNGs and JPEGs to WebP. If a name is taken, the app adds a number, starting with `icon (2).webp` for `icon.webp`. Other files stay unchanged. After saving, the app tells you how many images it couldn’t convert, including animated PNGs. The app saves the original ZIP and lets you know if it can’t read the archive, finds no PNGs or JPEGs, or encounters duplicate paths or symbolic links. It does the same if the archive exceeds 10,000 entries, 512 MiB per entry or 2 GiB total uncompressed.

The app accepts `blob:`, `data:` and `https:` downloads only from allowed Figma pages. Tabs with downloads in progress are excluded from automatic sleep and Review Inactive Tabs. If you close a tab or its WebContent process crashes during a transfer, the app discards the unfinished download and alerts you. You can still save completed downloads after closing the tab. Saving to another volume copies the file. At startup the app removes temporary folders left by processes that have exited.

The official Figma app asks for a location before downloading. This app starts the download before showing the sheet because it cannot wait inside the WebKit callback.

## File drops

Drag files from Finder onto the web page or canvas. If the page does not accept a drop and it would navigate to a local file, the existing navigation restriction blocks it.

## Crashed tabs

If a tab's WebContent process exits, the app shows a Something went wrong screen with Reload and Close tab buttons instead of reloading automatically. The tab keeps its position, title, pin and address, and shows ⚠ in place of RAM usage. Selecting it again does not reload it. Crashed tabs are excluded from the memory total and sleep. Reloading may lose unsynced edits, selection and undo history.

## Compatibility check

Run `cargo run --release --locked -- --probe` for three samples after a page load. Probe mode briefly changes the page title to transmit six flags. Logs omit file links, document titles and credentials. The flags report WebAssembly availability, WebGL 2 context creation, navigator.gpu presence, a login indicator, a large visible-size canvas and an editor URL pattern. These are heuristics. Verify rendering and interaction manually.

On the initial Apple Silicon test, the Figma login screen loaded. WebAssembly and WebGL 2 were available. The WebGPU API was absent. A user confirmed sign-in on the prototype. Authenticated edits, GPU performance, memory savings and compatibility with local fonts require separate checks.

Navigation is limited to HTTPS on figma.com and www.figma.com. This does not filter page subresources. Other popups and external identity providers are blocked, so SSO may fail. No Tauri commands or native permissions are granted to remote pages. WKWebView can retain its own session between launches. The app does not import desktop sessions.

For an editor smoke test, sign in using an available first-party flow and open a disposable design. Check zoom, pan, text input including Korean, undo, copy and paste, then reload and verify persistence. Avoid editing shared work during testing.

## Release

Run `sh release.sh` to extract a clean copy of a commit and build a Universal app for Apple Silicon and Intel. The script runs smoke tests for both architectures when the host can run them, then writes a DMG and SHA-256 checksum to `target/dist/<tag>/` (for example, `target/dist/v0.8.0/`). It installs the other Rust target with `rustup target add` if needed. Intel smoke tests on Apple Silicon require Rosetta. The app is ad hoc signed and not notarized.

Use `--commit <rev>` to select a commit (default: HEAD), `--skip-smoke` to skip smoke tests and `--notes <file>` to select release notes. Add `--publish` to publish with `gh`. Run the script from the repository root or a subfolder. Relative `--notes` paths are resolved from the current directory. Publishing requires a readable, non-empty notes file, a commit on the latest `origin/main`, and no remote tag or release with the same tag. After publishing, the script updates `latest.json` in the public Gist and verifies the result. This requires Gist write access and Python 3. If the update fails, the release stays published and the script prints the commands to retry. Without `--publish`, it prints the release and Gist commands without running them.

## Verification

CI runs on a macOS runner for pull requests targeting `main`, manual runs, and pushes to `main` that change `Cargo.lock`, `rust-toolchain.toml` or the workflow. These pushes populate the cache for pull requests. It checks formatting, clippy, tests, `package.sh` and extension script syntax. Pull requests that change only Markdown files are skipped. CI does not run smoke tests because they need a window and network access.

```sh
cargo fmt --check
cargo clippy --release --locked --all-targets -- -D warnings
cargo test --release --locked
sh package.sh
target/release/figma-plus --smoke-test
```
