---
"@agent-wechat/client-ui": patch
"@agent-wechat/desktop": patch
"@agent-wechat/rust-crates": patch
---

Check key readiness separately from sync statistics, limit background checks, and let slow reads time out so checking does not spin indefinitely. Serve already mirrored chat history without waiting on an active sync.
