---
"@agent-wechat/rust-crates": patch
---

Reuse account-local extension database connections and index WCDB mentions in batches to reduce SQLite writes and sync overhead.
