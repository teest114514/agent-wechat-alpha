# AgentWechat desktop

This workspace package builds the React client as a Tauri desktop app and bundles the native `wx`, FFmpeg and FFprobe executables. It is separate from `@agent-wechat/cli`: installing the npm CLI does not install the UI or desktop runtime.

On first launch choose **Use this device** or **Connect to another hub**. Desktop connection keys stay in the operating system's credential store: Keychain on macOS, Credential Manager on Windows, and Secret Service on Linux. A Linux desktop needs an available, unlocked Secret Service implementation.

The app passes a local hub's key through `wx serve --token-stdin`. It brokers API requests and event streams in the native layer, without placing the key in browser storage. The bundled and npm-installed CLI have the same credential behavior; neither accesses the desktop keyring. Independent CLI connections use their own protected token files and saved server settings. **Settings → Export key for CLI** creates a protected file for that setup.

The local hub is a child of the app and runs only while "This device" is selected, or while another hub is selected if **Settings → Keep this device’s hub running** is on. Switching to another hub stops it otherwise. Closing hides the window; the hub and message notifications keep running. Reopen it from the Dock on macOS, launch AgentWechat again, or choose **Open AgentWechat** from its tray/menu-bar icon.

On macOS, open **Desktop settings → Performance monitor** to see the app and its child processes, CPU use, and resident memory. Expand the panel to start sampling; close it to stop. See the time to the first usable screen and the cumulative reads and writes attributed by macOS to the desktop, its local Hub, and its verified WebKit networking process. This is not a physical SSD write counter. Use **Scan again** for a fresh breakdown of local app storage by type. The allocated column estimates filesystem blocks attributed to the files, not the space deleting them would reclaim. Remote hubs and external WeChat profiles are not included.

**Quit AgentWechat**, from the tray/menu-bar icon or the macOS app menu (⌘Q), requests shutdown of the exact child hub using its PID, hub ID and ownership generation. When the system ends the app without asking it first (macOS Quit from the Dock, logging out or shutting down), the app signals the hub to stop and waits up to five seconds. The hub runs with `wx serve --exit-with-parent`, so it also stops by itself if the app crashes or is forced to quit. The app never adopts another process, and remote hubs are not stopped. If a hub from an earlier run still holds the local port, settings offer **Stop leftover hub**, which stops it only after checking that it uses this app's data folder and accepts its saved key. Profiles and encryption keys stay in the app's data folder outside the installation directory.

Message notifications run in the native app for signed-in profiles on the selected hub, including while the window is hidden. Change **Settings → Message notifications** to turn them off, or use an account's settings to disable only that account on this device. The desktop-wide switch takes precedence. The app alerts for new incoming messages in chats known to be unmuted, after contact sync is ready. It suppresses the conversation being read in the focused window, history, outgoing messages and duplicate events. Starting the app begins at the current event boundary; it does not replay old alerts. Only message IDs and event cursors are kept in protected notification receipts.

Notifications for quoted replies show the reply text. If that text is unavailable, the preview says “Reply.”

Clicking an alert opens its account and conversation, scrolled to the message that raised it, while that hub is selected. Windows clicks are reported while the toast is on screen; Action Center activation remains a platform limitation of the notification plugin. OS notification settings and Do Not Disturb also apply. macOS and Windows delivery need installed-app acceptance.

## App updates

The installed app checks GitHub Releases after launch and every six hours. **Settings → App updates** also offers a manual check and an option to include prereleases. Prerelease builds include them by default. Checking never installs or restarts the app. **Install and restart** downloads and verifies the package before stopping the owned hub; profiles, saved connections and credentials stay outside the installation. A remote hub is never upgraded by this app.

Each release publishes `desktop-updater.json`, with a version and platform-specific URL/signature. Tauri verifies the package with the embedded public key and requires its signed version to match. Older/equal versions are not offered. Update signing is separate from Apple/Windows signing and hub access keys. macOS uses the notarized, stapled app archive; Windows uses the final signed NSIS installer; Linux uses the DEB and may request system permission to install it. Debug builds do not check automatically.

## Build

Install the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your platform, Node 24 and the pinned Rust toolchain. Then:

```bash
pnpm install --frozen-lockfile
pnpm --filter @agent-wechat/shared build
cargo build --release --locked --manifest-path packages/native-client-rust/Cargo.toml --target YOUR_TARGET -p wx-native
pnpm --filter @agent-wechat/desktop prepare:sidecars --target YOUR_TARGET
pnpm --filter @agent-wechat/desktop app:build --target YOUR_TARGET --bundles YOUR_FORMAT
```

| Target | Format |
| --- | --- |
| `aarch64-apple-darwin` | `app` or `dmg` |
| `x86_64-pc-windows-msvc` | `nsis` |
| `aarch64-pc-windows-msvc` | `nsis` |
| `x86_64-unknown-linux-gnu` | `deb` |
| `aarch64-unknown-linux-gnu` | `deb` |

Media helpers are downloaded from the pinned FFmpeg static release and checked against committed SHA-256 hashes. Their licenses, upstream build information and source links accompany the app. Windows ARM64 uses x64 FFmpeg/FFprobe helpers through Windows emulation. Release Linux DEBs target Ubuntu 24.04 or newer compatible systems.

## Validation and releases

`desktop.yml` builds unsigned PR installers on the native platform runners. The version-package release calls the same workflow with signing enabled. See the repository's [release instructions](../../RELEASING.md) for signing, notarization and artifact validation. A successful build or simulator check does not establish actual WeChat login or media compatibility on a new operating system; installed-app acceptance remains required.

### Local macOS history preparation

Before a new account signs in, the local hub offers an optional key-capture guide. Select your own local WeChat profile and authorize capture. The helper requires Python 3 with the `frida` module (it checks Homebrew Python before the system Python). Quit any existing official WeChat session first. The helper launches its own WeChat process, uses LaunchServices to preserve WeChat’s normal profile context, observes database passphrases while you sign in, and verifies each discovered encrypted database against decrypted SQLite fields. Salt-matched candidates are tried first, followed by previously saved and other captured candidates for the selected profile. Open chat images so the selected profile’s locally derived image key can be verified against a thumbnail. Progress shows candidate counts, salt matches and categorized failures (no candidate, unreadable or short page, and candidates rejected by page validation), never keys.

Capture times out after 120 seconds and can be cancelled. It asks only its launched app to quit normally; if exit fails, native sign-in stays blocked. Prepared files have owner-only permissions and are enabled only after native sign-in proves the same account. Missing configuration, inaccessible files, unsupported app builds or macOS attach restrictions may prevent capture. The app does not change signing, SIP or other system protections.

The preparation screen lists each local WeChat profile’s current database and image-key readiness. Checking is read-only and does not start WeChat. Choose setup for an unprepared profile, or reacquire or reuse an already verified profile. Prepared files are kept separately by local profile, including across new hub-account setup; older per-account preparation records remain readable. Reuse rechecks the selected profile and requires the official app to be stopped before continuing. Native sign-in still verifies the selected account identity before applying keys.

On the account picker, a saved image key awaiting verification is checked automatically every 10 seconds while the page is visible, and immediately when it returns to the foreground. Temporary read failures back off to 30 seconds. Checking stops after successful verification or navigation; it never launches WeChat or captures another key. The verifier checks recent same-profile thumbnails rather than rejecting a key based only on the first sample.
