//! Account-local storage for Chatlog features, separate from the upstream sidecar.
use crate::*;
use anyhow::ensure;
use rusqlite::{
    params_from_iter, types::ToSqlOutput, OpenFlags, OptionalExtension, TransactionBehavior,
};
use std::time::Duration;

const SCHEMA: &str = include_str!("extensions_schema.sql");
const LEGACY_TABLES: [&str; 9] = [
    "recalled_snapshots",
    "mention_records",
    "mcp_settings",
    "keyword_push_config",
    "keyword_push_logs",
    "summary_llm_config",
    "scheduled_summary_rules",
    "scheduled_summary_jobs",
    "scheduled_summary_deliveries",
];
const NOFOLLOW: OpenFlags = OpenFlags::SQLITE_OPEN_NOFOLLOW.union(OpenFlags::SQLITE_OPEN_NO_MUTEX);

fn table_exists(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        [name],
        |row| row.get(0),
    )
}

pub(crate) fn is_legacy_alpha_control_schema(
    db: &Connection,
    version: i64,
) -> rusqlite::Result<bool> {
    Ok((16..=18).contains(&version)
        && table_exists(db, "recalled_snapshots")?
        && table_exists(db, "mention_records")?)
}

fn strip_tables(db: &Connection) -> Result<()> {
    for table in LEGACY_TABLES {
        db.execute(&format!("DROP TABLE IF EXISTS {table}"), [])?;
    }
    db.pragma_update(None, "user_version", operations::ACCOUNT_SCHEMA_VERSION)?;
    Ok(())
}

pub(crate) fn strip_legacy_alpha_control_tables(db: &mut Connection) -> Result<()> {
    let tx = db.transaction()?;
    strip_tables(&tx)?;
    tx.commit()?;
    Ok(())
}

fn has_migrated(db: &Connection) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM extensions_meta WHERE key='legacy_control_migrated' AND value='1')",
        [],
        |row| row.get(0),
    )
}

fn copy_table(source: &Connection, dest: &Connection, table: &str) -> Result<()> {
    let select = format!("SELECT * FROM {table}");
    // Preserve relative rowid order for equally timed summary jobs.
    let mut query = source.prepare(&format!("{select} ORDER BY rowid"))?;
    let target = dest.prepare(&select)?;
    let columns = query.column_names();
    ensure!(
        columns == target.column_names(),
        "legacy extension table {table} has unexpected columns"
    );
    let placeholders = (1..=columns.len())
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>();
    let equal = columns
        .iter()
        .zip(&placeholders)
        .map(|(name, param)| {
            let name = format!("\"{}\"", name.replace('"', "\"\""));
            format!("{name} IS {param} AND typeof({name})=typeof({param})")
        })
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut identical = dest.prepare(&format!(
        "SELECT EXISTS(SELECT 1 FROM {table} WHERE {equal})"
    ))?;
    let mut insert = dest.prepare(&format!(
        "INSERT OR IGNORE INTO {table} VALUES ({})",
        placeholders.join(", ")
    ))?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        let values = (0..placeholders.len())
            .map(|i| row.get_ref(i).map(ToSqlOutput::Borrowed))
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if insert.execute(params_from_iter(&values))? == 0 {
            // A retry may find an identical row. Never authorize deletion of
            // the source if IGNORE hid a constraint violation or different row.
            let exists: bool = identical.query_row(params_from_iter(&values), |r| r.get(0))?;
            ensure!(exists, "conflicting legacy extension row in {table}");
        }
    }
    Ok(())
}

fn copy_sequences(source: &Connection, dest: &Connection) -> Result<()> {
    for table in [
        "mention_records",
        "keyword_push_logs",
        "scheduled_summary_deliveries",
    ] {
        let seq: Option<i64> = source
            .query_row(
                "SELECT seq FROM sqlite_sequence WHERE name=?1",
                [table],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(seq) = seq {
            // Even deleted rows can have issued IDs (e.g. a mention cursor).
            if dest.execute(
                "UPDATE sqlite_sequence SET seq=max(seq,?2) WHERE name=?1",
                params![table, seq],
            )? == 0
            {
                dest.execute(
                    "INSERT INTO sqlite_sequence(name,seq) VALUES(?1,?2)",
                    params![table, seq],
                )?;
            }
        }
    }
    Ok(())
}

impl Store {
    pub(crate) fn extensions_path(&self, account: &str) -> Result<PathBuf> {
        let dir = self.account_dir(account)?;
        // Validate the account path components before any recursive creation.
        for path in [
            dir.parent().context("account needs a parent")?,
            dir.as_path(),
        ] {
            ensure!(
                fs::symlink_metadata(path)?.is_dir() && wechat_platform::private_path(path)?,
                "invalid account directory permissions"
            );
        }
        let agent = dir.join("agent");
        match fs::symlink_metadata(&agent) {
            Ok(meta) => ensure!(
                meta.is_dir() && wechat_platform::private_path(&agent)?,
                "invalid agent directory permissions"
            ),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(agent.join("extensions.sqlite"))
    }

    // Callers hold the registry lock and have rechecked registration.
    fn extensions_db(&self, account: &str) -> Result<Connection> {
        let path = self.extensions_path(account)?;
        let parent = path.parent().context("extension database needs a parent")?;
        wechat_platform::private_dir(parent)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                wechat_platform::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&path)?
                    .sync_all()?;
                wechat_platform::sync_dir(parent)?;
            }
            Err(e) => return Err(e.into()),
        }
        admission::validate_family(&path)?;
        let mut db =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE | NOFOLLOW)?;
        db.busy_timeout(Duration::from_secs(2))?;
        db.pragma_update(None, "trusted_schema", false)?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            (0..=1).contains(&version),
            "unsupported account extension schema"
        );
        if version == 0 {
            let empty: bool =
                db.query_row("SELECT NOT EXISTS(SELECT 1 FROM sqlite_master)", [], |r| {
                    r.get(0)
                })?;
            ensure!(empty, "unrecognized account extension schema");
        }
        let mode: String = db.query_row("PRAGMA journal_mode=WAL", [], |r| r.get(0))?;
        ensure!(
            mode.eq_ignore_ascii_case("wal"),
            "could not enable extension database WAL"
        );
        db.pragma_update(None, "synchronous", "NORMAL")?;
        if version == 0 {
            let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
            tx.execute_batch(SCHEMA)?;
            tx.commit()?;
        }
        Ok(db)
    }

    pub(crate) fn with_extensions_db<T>(
        &self,
        account: &str,
        f: impl FnOnce(&mut Connection) -> Result<T>,
    ) -> Result<T> {
        if let Some(snapshot) = &self.snapshot {
            ensure!(
                snapshot.account == account,
                "read snapshot account mismatch"
            );
            let mut db = snapshot
                .extensions
                .lock()
                .map_err(|_| anyhow::anyhow!("read snapshot unavailable"))?;
            if db.is_none() {
                // No extension file existed when this snapshot was pinned.
                let empty = Connection::open_in_memory()?;
                empty.execute_batch(SCHEMA)?;
                empty.pragma_update(None, "query_only", true)?;
                *db = Some(empty);
            }
            return f(db.as_mut().expect("extensions snapshot initialized"));
        }
        let guard = self
            .db
            .lock()
            .map_err(|_| anyhow::anyhow!("registry lock poisoned"))?;
        Self::require_registered(&guard, account)?;
        let mut db = self.extensions_db(account)?;
        if !has_migrated(&db)? {
            // An extension method can be the first account operation after an
            // upgrade. Make old records visible before accepting new writes.
            self.migrate_legacy_extensions_from_control(
                account,
                &self.account_dir(account)?.join("agent/control.sqlite"),
            )?;
        }
        f(&mut db)
    }

    // The original sidecar has passed scratch admission. Reserve its writer
    // lock so nothing can change between the read-only copy and the drop.
    pub(crate) fn migrate_and_strip_legacy_extensions(
        &self,
        account: &str,
        path: &Path,
        db: &mut Connection,
    ) -> Result<()> {
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            is_legacy_alpha_control_schema(&tx, version)?,
            "legacy account sidecar schema changed during admission"
        );
        self.migrate_legacy_extensions_from_control(account, path)
            .context("could not migrate legacy account extensions; control tables preserved")?;
        ensure!(
            has_migrated(&self.extensions_db(account)?)?,
            "legacy extension copy not committed; control tables preserved"
        );
        strip_tables(&tx)?;
        tx.commit()?;
        Ok(())
    }

    fn migrate_legacy_extensions_from_control(
        &self,
        account: &str,
        control_path: &Path,
    ) -> Result<()> {
        match fs::symlink_metadata(control_path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.into()),
            Ok(_) => admission::validate_family(control_path)?,
        }
        let mut source =
            Connection::open_with_flags(control_path, OpenFlags::SQLITE_OPEN_READ_ONLY | NOFOLLOW)?;
        source.busy_timeout(Duration::from_secs(2))?;
        source.pragma_update(None, "trusted_schema", false)?;
        let source = source.transaction()?;
        let version = source.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if !is_legacy_alpha_control_schema(&source, version)? {
            return Ok(());
        }

        let mut dest = self.extensions_db(account)?;
        // The copy must survive power loss before the other database can drop
        // its tables. Use FULL for this write only; normal opens use NORMAL.
        dest.pragma_update(None, "synchronous", "FULL")?;
        let tx = dest.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !has_migrated(&tx)? {
            for table in LEGACY_TABLES {
                if table_exists(&source, table)? {
                    copy_table(&source, &tx, table)?;
                }
            }
            copy_sequences(&source, &tx)?;
            tx.execute(
                "INSERT INTO extensions_meta(key,value) VALUES('legacy_control_migrated','1')",
                [],
            )?;
        }
        tx.commit()?;
        wechat_platform::sync_dir(
            control_path
                .parent()
                .context("control database needs a parent")?,
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::types::Value;
    use serde_json::json;

    const ACCOUNT: &str = "alpha";
    const SEED: &str = r#"
        INSERT INTO recalled_snapshots VALUES
          ('group','100','m1','sender',49,57,'原文','{ "quote":true }',NULL,'[1]',123,'date'),
          ('group','101',NULL,NULL,1,NULL,CAST(x'ff' AS TEXT),NULL,NULL,NULL,NULL,'date2');
        INSERT INTO mention_records VALUES (24,'group','100','m1',NULL,'all','提醒',123,'wcdb','date');
        INSERT INTO mcp_settings VALUES (1,1,0,'fixture-local',1,'fixture-remote','local',1,'date');
        INSERT INTO keyword_push_config VALUES
          (1,0,'alert','text','post','[]','https://fixture.invalid',1,2,0,'[]','[]',123,'date');
        INSERT INTO keyword_push_logs VALUES
          (12,'event','group','100',NULL,'alert','post','target','body','sent',NULL,123,'date');
        INSERT INTO summary_llm_config VALUES (1,'custom','https://fixture.invalid','model','fixture-key','date');
        INSERT INTO scheduled_summary_rules VALUES
          ('rule','Daily',1,'UTC','daily','21:00',1,24,'custom','18:00','22:00',1,'["group"]','["peer"]','focus',0,123,'date');
        INSERT INTO scheduled_summary_jobs VALUES
          ('job','rule','Daily',1,2,'completed',0,'摘要','{ "summary":1 }',2,'partial','error',123,'date');
        INSERT INTO scheduled_summary_deliveries VALUES
          (19,'job','rule','Daily','peer','submitted',NULL,1,123,'date');
        UPDATE sqlite_sequence SET seq=90 WHERE name='mention_records';
    "#;

    fn fixture() -> Result<(tempfile::TempDir, Store, PathBuf, PathBuf)> {
        let temp = tempfile::tempdir()?;
        let store = Store::open(&temp.path().join("data"))?;
        store.create_account(ACCOUNT)?;
        let extensions = store.extensions_path(ACCOUNT)?;
        let control = extensions.with_file_name("control.sqlite");
        Ok((temp, store, control, extensions))
    }

    fn seed_legacy(store: &Store, path: &Path, version: i64) -> Result<Connection> {
        store.put_runtime(ACCOUNT, "ordinary-state", b"original")?;
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; BEGIN IMMEDIATE;")?;
        db.execute_batch(SCHEMA)?;
        db.execute_batch(SEED)?;
        db.execute_batch("DROP TABLE extensions_meta;")?;
        for table in match version {
            16 => &LEGACY_TABLES[2..],
            17 => &LEGACY_TABLES[8..],
            18 => &[],
            _ => unreachable!(),
        } {
            db.execute(&format!("DROP TABLE {table}"), [])?;
        }
        db.pragma_update(None, "user_version", version)?;
        db.execute_batch("COMMIT;")?;
        Ok(db)
    }

    fn version(db: &Connection) -> rusqlite::Result<i64> {
        db.pragma_query_value(None, "user_version", |r| r.get(0))
    }

    fn assert_upstream_control(path: &Path) -> Result<()> {
        let db = Connection::open(path)?;
        assert_eq!(version(&db)?, 15);
        for table in LEGACY_TABLES {
            assert!(!table_exists(&db, table)?, "{table}");
        }
        Ok(())
    }

    #[test]
    fn fresh_account_round_trips_all_nine_extension_tables() -> Result<()> {
        let (_temp, store, control, extensions) = fixture()?;
        store.runtime(ACCOUNT, "unused")?;
        assert_upstream_control(&control)?;
        assert!(!extensions.exists());
        assert!(store.load_mcp_settings("unregistered").is_err());
        assert!(store.load_mcp_settings("../alpha").is_err());

        let recall: RecalledSnapshot = serde_json::from_value(json!({
            "threadId": "group", "serverId": "1", "type": 1, "originalBody": "original",
            "capturedAt": "date"
        }))?;
        assert!(store.save_recalled_snapshot(ACCOUNT, &recall)?);
        assert_eq!(
            store
                .recalled_snapshot(ACCOUNT, "group", "1")?
                .unwrap()
                .original_body
                .as_deref(),
            Some("original")
        );
        assert!(store.upsert_mention_record(
            ACCOUNT, "group", "2", None, None, "direct", "mention", 2, "agent"
        )?);
        assert_eq!(
            store
                .list_mention_records(ACCOUNT, &MentionQuery::default())?
                .items[0]
                .summary,
            "mention"
        );
        store.save_mcp_settings(
            ACCOUNT,
            &McpAccountSettings {
                local_token: "fixture".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(
            store.load_mcp_settings(ACCOUNT)?.unwrap().local_token,
            "fixture"
        );
        store.save_keyword_push_config(
            ACCOUNT,
            &KeywordPushConfig {
                keywords: "alert".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(store.load_keyword_push_config(ACCOUNT)?.keywords, "alert");
        assert!(store
            .claim_keyword_push_event(
                ACCOUNT, "event", "group", "2", None, "alert", "post", "target", "body", 2
            )?
            .is_some());
        assert!(store
            .claim_keyword_push_event(
                ACCOUNT, "event", "group", "2", None, "alert", "post", "target", "body", 2
            )?
            .is_none());
        assert_eq!(
            store.list_keyword_push_logs(ACCOUNT, 10)?[0].event_key,
            "event"
        );
        store.save_summary_llm_config(
            ACCOUNT,
            &SummaryLlmConfig {
                api_key: "fixture".into(),
                ..Default::default()
            },
        )?;
        assert_eq!(store.load_summary_llm_config(ACCOUNT)?.api_key, "fixture");
        let rule: ScheduledSummaryRule = serde_json::from_value(json!({
            "id": "rule", "name": "Daily", "enabled": true, "timezone": "UTC", "schedule": "daily",
            "timeHhmm": "21:00", "weekday": 1, "hours": 24, "windowKind": "previous_cycle",
            "autoSend": false, "sources": ["group"], "recipients": [], "focus": "", "combined": true,
            "nextAt": 0, "updatedAt": ""
        }))?;
        store.upsert_summary_rule(ACCOUNT, &rule)?;
        assert_eq!(
            store.get_summary_rule(ACCOUNT, "rule")?.unwrap().sources,
            ["group"]
        );
        let job: ScheduledSummaryJob = serde_json::from_value(json!({
            "id": "job", "ruleId": "rule", "ruleName": "Daily", "windowStart": 1,
            "windowEnd": 2, "state": "completed", "preview": false, "summaryText": "summary",
            "messageCount": 1, "deliveryStatus": "none", "createdAt": 2, "updatedAt": ""
        }))?;
        store.save_summary_job(ACCOUNT, &job)?;
        let attempt = store.record_summary_delivery(
            ACCOUNT,
            "job",
            "rule",
            "Daily",
            "peer",
            "submitted",
            None,
            false,
            3,
        )?;
        let saved = store.get_summary_job(ACCOUNT, "job")?.unwrap();
        assert_eq!(saved.summary_text, "summary");
        assert_eq!(saved.deliveries[0].id, attempt);

        assert!(wechat_platform::private_path(&extensions)?);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&extensions)?.permissions().mode() & 0o777,
                0o600
            );
        }
        store.with_extensions_db(ACCOUNT, |db| {
            assert_eq!(version(db)?, 1);
            let journal: String = db.pragma_query_value(None, "journal_mode", |r| r.get(0))?;
            let sync: i64 = db.pragma_query_value(None, "synchronous", |r| r.get(0))?;
            let timeout: i64 = db.pragma_query_value(None, "busy_timeout", |r| r.get(0))?;
            assert_eq!((journal.as_str(), sync, timeout), ("wal", 1, 2000));
            for table in LEGACY_TABLES {
                let count: i64 =
                    db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
                assert_eq!(count, 1, "{table}");
            }
            Ok(())
        })?;
        assert_upstream_control(&control)?;
        Ok(())
    }

    type RawRow = Vec<(String, Option<Vec<u8>>)>;

    // Compare raw logical SQLite values, including NULLs, blobs and even an
    // invalid UTF-8 TEXT value: migration must not deserialize app data.
    fn raw_rows(db: &Connection, table: &str) -> rusqlite::Result<Vec<RawRow>> {
        let columns = db
            .prepare(&format!("SELECT * FROM {table}"))?
            .column_names()
            .iter()
            .map(|name| format!("typeof({name}), CAST({name} AS BLOB)"))
            .collect::<Vec<_>>();
        let mut stmt = db.prepare(&format!(
            "SELECT {} FROM {table} ORDER BY rowid",
            columns.join(", ")
        ))?;
        let rows = stmt.query_map([], |row| {
            (0..columns.len())
                .map(|i| Ok((row.get(2 * i)?, row.get(2 * i + 1)?)))
                .collect()
        })?;
        rows.collect()
    }

    #[test]
    fn copies_all_legacy_rows_and_sequences_from_committed_wal_before_normalizing() -> Result<()> {
        let (_temp, store, control, extensions) = fixture()?;
        let legacy = seed_legacy(&store, &control, 18)?;
        let expected = LEGACY_TABLES.map(|table| raw_rows(&legacy, table).unwrap());
        assert!(fs::metadata(control.with_file_name("control.sqlite-wal"))?.len() > 32);
        let root = store.root.clone();
        drop(store);

        let store = Store::open(&root)?;
        assert_eq!(
            store.runtime(ACCOUNT, "ordinary-state")?.as_deref(),
            Some(b"original".as_slice())
        );
        assert_upstream_control(&control)?;
        assert!(!table_exists(&legacy, "mention_records")?);
        let db = Connection::open(&extensions)?;
        for (table, rows) in LEGACY_TABLES.into_iter().zip(expected) {
            assert_eq!(raw_rows(&db, table)?, rows, "{table}");
        }
        assert!(has_migrated(&db)?);
        let seq = db.query_row(
            "SELECT seq FROM sqlite_sequence WHERE name='mention_records'",
            [],
            |r| r.get::<_, i64>(0),
        )?;
        assert_eq!(seq, 90);
        assert!(store.upsert_mention_record(
            ACCOUNT, "group", "new", None, None, "all", "new", 321, "agent"
        )?);
        assert!(
            store
                .list_mention_records(ACCOUNT, &MentionQuery::default())?
                .items[0]
                .id
                > 90
        );
        Ok(())
    }

    #[test]
    fn legacy_v16_and_v17_work_when_extensions_are_accessed_first() -> Result<()> {
        for version in [16, 17] {
            let (_temp, store, control, extensions) = fixture()?;
            drop(seed_legacy(&store, &control, version)?);
            assert_eq!(
                store
                    .list_mention_records(ACCOUNT, &MentionQuery::default())?
                    .total,
                1
            );
            if version == 17 {
                assert!(store
                    .get_summary_job(ACCOUNT, "job")?
                    .unwrap()
                    .deliveries
                    .is_empty());
            }
            assert!(has_migrated(&Connection::open(&extensions)?)?);
            store.runtime(ACCOUNT, "ordinary-state")?;
            assert_upstream_control(&control)?;
        }
        Ok(())
    }

    #[test]
    fn unknown_v16_is_rejected_even_with_one_legacy_marker() -> Result<()> {
        let (_temp, store, control, extensions) = fixture()?;
        let db = Connection::open(&control)?;
        for sql in [
            "PRAGMA user_version=16;",
            "CREATE TABLE recalled_snapshots(unrelated TEXT);",
        ] {
            db.execute_batch(sql)?;
            let error = store.runtime(ACCOUNT, "unused").unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("unsupported account sidecar schema"),
                "{error:#}"
            );
            assert_eq!(version(&db)?, 16);
            assert!(!extensions.exists());
        }
        assert!(table_exists(&db, "recalled_snapshots")?);
        Ok(())
    }

    #[test]
    fn conflict_rolls_back_copy_preserves_control_and_allows_retry() -> Result<()> {
        let (_temp, store, control, extensions) = fixture()?;
        store.save_mcp_settings(ACCOUNT, &McpAccountSettings::default())?;
        let legacy = seed_legacy(&store, &control, 18)?;
        let error = store.runtime(ACCOUNT, "ordinary-state").unwrap_err();
        assert!(format!("{error:#}").contains("conflicting legacy extension row in mcp_settings"));
        assert_eq!(version(&legacy)?, 18);
        for table in LEGACY_TABLES {
            assert!(table_exists(&legacy, table)?);
        }
        let db = Connection::open(&extensions)?;
        assert!(!has_migrated(&db)?);
        assert!(raw_rows(&db, "recalled_snapshots")?.is_empty());
        assert!(raw_rows(&db, "mention_records")?.is_empty());
        db.execute("DELETE FROM mcp_settings", [])?;
        store.runtime(ACCOUNT, "ordinary-state")?;
        assert_upstream_control(&control)?;
        assert_eq!(
            store.load_mcp_settings(ACCOUNT)?.unwrap().local_token,
            "fixture-local"
        );
        Ok(())
    }

    #[test]
    fn completed_copy_is_not_replayed_before_control_normalizes() -> Result<()> {
        let (_temp, store, control, _) = fixture()?;
        let legacy = seed_legacy(&store, &control, 18)?;
        let mut settings = store.load_mcp_settings(ACCOUNT)?.unwrap();
        assert_eq!(version(&legacy)?, 18);
        settings.local_token = "new-token".into();
        store.save_mcp_settings(ACCOUNT, &settings)?;
        store.runtime(ACCOUNT, "ordinary-state")?;
        assert_upstream_control(&control)?;
        assert_eq!(
            store.load_mcp_settings(ACCOUNT)?.unwrap().local_token,
            "new-token"
        );
        Ok(())
    }

    #[test]
    fn removal_admits_legacy_control_without_deleting_extension_data() -> Result<()> {
        let (_temp, store, control, extensions) = fixture()?;
        drop(seed_legacy(&store, &control, 18)?);
        store.remove_account(ACCOUNT)?;
        assert_upstream_control(&control)?;
        assert!(store.load_mcp_settings(ACCOUNT).is_err());
        let db = Connection::open(&extensions)?;
        let token: Value =
            db.query_row("SELECT local_token FROM mcp_settings", [], |r| r.get(0))?;
        assert_eq!(token, Value::Text("fixture-local".into()));
        Ok(())
    }

    #[test]
    fn read_snapshots_pin_extensions_without_creating_a_file_or_allowing_writes() -> Result<()> {
        let (_temp, store, _control, extensions) = fixture()?;
        let store = Arc::new(store);
        let empty = store.read_snapshot(ACCOUNT)?;
        assert!(empty.load_mcp_settings(ACCOUNT)?.is_none());
        assert!(!extensions.exists());
        let mut settings = McpAccountSettings {
            local_token: "old".into(),
            ..Default::default()
        };
        store.save_mcp_settings(ACCOUNT, &settings)?;
        let pinned = store.read_snapshot(ACCOUNT)?;
        settings.local_token = "new".into();
        store.save_mcp_settings(ACCOUNT, &settings)?;
        assert!(empty.load_mcp_settings(ACCOUNT)?.is_none());
        assert_eq!(
            pinned.load_mcp_settings(ACCOUNT)?.unwrap().local_token,
            "old"
        );
        assert!(pinned.load_mcp_settings("other").is_err());
        assert!(pinned.save_mcp_settings(ACCOUNT, &settings).is_err());
        assert_eq!(
            store.load_mcp_settings(ACCOUNT)?.unwrap().local_token,
            "new"
        );
        Ok(())
    }
}
