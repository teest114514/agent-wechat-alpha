-- Local recall content retention snapshots and group mention records.
-- Snapshots preserve original message content before recall projection clears
-- the official profile row, without altering existing recall compliance routes.
CREATE TABLE IF NOT EXISTS recalled_snapshots(
    thread_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    message_id TEXT,
    sender_id TEXT,
    message_type INTEGER NOT NULL,
    app_message_type INTEGER,
    original_body TEXT,
    original_quote_json TEXT,
    original_link_json TEXT,
    media_summary_json TEXT,
    created_at INTEGER,
    captured_at TEXT NOT NULL,
    PRIMARY KEY(thread_id, server_id)
);
CREATE INDEX IF NOT EXISTS recalled_snapshots_captured ON recalled_snapshots(captured_at DESC);

CREATE TABLE IF NOT EXISTS mention_records(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    thread_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    message_id TEXT,
    sender_id TEXT,
    mention_kind TEXT NOT NULL CHECK(mention_kind IN ('direct', 'all')),
    summary TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    source TEXT NOT NULL DEFAULT 'agent',
    indexed_at TEXT NOT NULL,
    UNIQUE(thread_id, server_id)
);
CREATE INDEX IF NOT EXISTS mention_records_order ON mention_records(created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS mention_records_kind ON mention_records(mention_kind, created_at DESC, id DESC);
-- Per-account local & remote MCP settings, keyword push rules/logs,
-- and scheduled chat summary LLM config, rules, and job history.

CREATE TABLE IF NOT EXISTS mcp_settings(
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    enabled INTEGER NOT NULL DEFAULT 1,
    writes_enabled INTEGER NOT NULL DEFAULT 0,
    local_token TEXT NOT NULL DEFAULT '',
    remote_enabled INTEGER NOT NULL DEFAULT 0,
    remote_token TEXT NOT NULL DEFAULT '',
    remote_origin TEXT NOT NULL DEFAULT '',
    imported_from_chatlog INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS keyword_push_config(
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    paused INTEGER NOT NULL DEFAULT 1,
    keywords TEXT NOT NULL DEFAULT '',
    keyword_mode TEXT NOT NULL DEFAULT 'text',
    notify_mode TEXT NOT NULL DEFAULT 'post',
    native_targets TEXT NOT NULL DEFAULT '',
    post_url TEXT NOT NULL DEFAULT '',
    before_count INTEGER NOT NULL DEFAULT 0,
    after_count INTEGER NOT NULL DEFAULT 0,
    forward_all INTEGER NOT NULL DEFAULT 0,
    forward_contacts TEXT NOT NULL DEFAULT '',
    forward_chatrooms TEXT NOT NULL DEFAULT '',
    effective_at INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS keyword_push_logs(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    event_key TEXT NOT NULL UNIQUE,
    thread_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    sender_id TEXT,
    matched_keyword TEXT NOT NULL DEFAULT '',
    channel TEXT NOT NULL,
    target TEXT NOT NULL,
    body_preview TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL,
    error TEXT,
    created_at INTEGER NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS keyword_push_logs_created ON keyword_push_logs(created_at DESC, id DESC);

CREATE TABLE IF NOT EXISTS summary_llm_config(
    singleton INTEGER PRIMARY KEY CHECK(singleton = 1),
    provider TEXT NOT NULL DEFAULT 'deepseek',
    base_url TEXT NOT NULL DEFAULT 'https://api.deepseek.com',
    model TEXT NOT NULL DEFAULT 'deepseek-chat',
    api_key TEXT NOT NULL DEFAULT '',
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scheduled_summary_rules(
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0,
    timezone TEXT NOT NULL DEFAULT 'Asia/Shanghai',
    schedule TEXT NOT NULL DEFAULT 'daily',
    time_hhmm TEXT NOT NULL DEFAULT '21:00',
    weekday INTEGER NOT NULL DEFAULT 1,
    hours INTEGER NOT NULL DEFAULT 24,
    window_kind TEXT NOT NULL DEFAULT 'previous_cycle',
    custom_start TEXT,
    custom_end TEXT,
    auto_send INTEGER NOT NULL DEFAULT 0,
    sources_json TEXT NOT NULL DEFAULT '[]',
    recipients_json TEXT NOT NULL DEFAULT '[]',
    focus TEXT NOT NULL DEFAULT '',
    combined INTEGER NOT NULL DEFAULT 1,
    next_at INTEGER NOT NULL DEFAULT 0,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS scheduled_summary_jobs(
    id TEXT PRIMARY KEY,
    rule_id TEXT NOT NULL,
    rule_name TEXT NOT NULL,
    window_start INTEGER NOT NULL,
    window_end INTEGER NOT NULL,
    state TEXT NOT NULL,
    preview INTEGER NOT NULL DEFAULT 1,
    summary_text TEXT NOT NULL DEFAULT '',
    summary_json TEXT,
    message_count INTEGER NOT NULL DEFAULT 0,
    delivery_status TEXT NOT NULL DEFAULT 'none',
    error TEXT,
    created_at INTEGER NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS scheduled_summary_jobs_created ON scheduled_summary_jobs(created_at DESC);
CREATE TABLE IF NOT EXISTS scheduled_summary_deliveries(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    job_id TEXT NOT NULL,
    rule_id TEXT NOT NULL,
    rule_name TEXT NOT NULL,
    recipient_id TEXT NOT NULL,
    status TEXT NOT NULL,
    error TEXT,
    is_test INTEGER NOT NULL DEFAULT 0,
    sent_at INTEGER NOT NULL,
    created_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS scheduled_summary_deliveries_job ON scheduled_summary_deliveries(job_id, id DESC);
CREATE INDEX IF NOT EXISTS scheduled_summary_deliveries_sent ON scheduled_summary_deliveries(sent_at DESC, id DESC);

CREATE TABLE extensions_meta(
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

PRAGMA user_version=1;
