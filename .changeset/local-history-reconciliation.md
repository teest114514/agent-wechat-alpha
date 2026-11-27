---
"@agent-wechat/rust-crates": patch
"@agent-wechat/client-ui": patch
---

Keep the local chat-history mirror and checkpoints from leaking across source-directory changes. Write and notify only for changed messages, and recheck older edits when the user runs a manual sync. Move local history queries off the async request executor.

Restore contact and Channels previews, and retry temporary avatar read failures without retaining all previously viewed avatar images in memory.
