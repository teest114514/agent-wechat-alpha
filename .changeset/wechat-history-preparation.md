---
"@agent-wechat/desktop": patch
"@agent-wechat/rust-crates": patch
"@agent-wechat/client-ui": patch
---

Before signing in to a new profile on the local macOS hub, optionally prepare local chat history by opening the official WeChat app, signing in there, and quitting it normally.

Capture local database keys with an opt-in Frida helper and derive the selected account’s image key with thumbnail verification. Stream metadata-only progress to the pre-sign-in guide, quit the helper’s official app normally, and bind the prepared keys only after the native account identity matches.

Use LaunchServices for local WeChat startup, capture input passphrases, verify per-database candidates against decrypted SQLite fields, and show candidate counts and categorized verification failures without exposing keys.

Show read-only per-profile key readiness before capture, keep prepared files in independent local profile slots, and offer setup, reacquisition and reuse without mixing account identities.

Show account-scoped database coverage and image-key readiness directly on each account card in the account picker, preserving the existing open-chat and profile-management actions.

Automatically retry pending image-key sample verification while the account picker is visible, stop polling after success or navigation, and refresh the account readiness without manual rechecking.
