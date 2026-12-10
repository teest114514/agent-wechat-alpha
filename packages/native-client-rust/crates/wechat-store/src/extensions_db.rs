//! Account-local storage for Chatlog features, separate from the upstream sidecar.
use crate::*;
use anyhow::ensure;
use rusqlite::{
    config::DbConfig, params_from_iter, types::ToSqlOutput, OpenFlags, OptionalExtension,
    TransactionBehavior,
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
const COMPANIONS: [&str; 3] = [
    "extensions.sqlite-wal",
    "extensions.sqlite-shm",
    "extensions.sqlite-journal",
];

type ExtensionsSlot = Arc<Mutex<Option<CachedExtensions>>>;
type CompanionIdentities = [Option<FileIdentity>; COMPANIONS.len()];

#[derive(Default)]
pub(crate) struct ExtensionsPool {
    slots: Mutex<BTreeMap<String, ExtensionsSlot>>,
    removal_generation: AtomicU64,
}

struct CachedExtensions {
    path: PathBuf,
    identity: FileIdentity,
    companions: CompanionIdentities,
    migrated: bool,
    conn: Connection,
}

impl ExtensionsPool {
    fn slot(&self, account: &str, generation: Option<u64>) -> Result<Option<ExtensionsSlot>> {
        let mut slots = self
            .slots
            .lock()
            .map_err(|_| anyhow::anyhow!("extensions pool lock poisoned"))?;
        if generation.is_some_and(|n| n != self.removal_generation.load(Ordering::Relaxed)) {
            return Ok(None);
        }
        Ok(Some(slots.entry(account.to_owned()).or_default().clone()))
    }

    fn is_current(&self, account: &str, slot: &ExtensionsSlot) -> Result<bool> {
        let slots = self
            .slots
            .lock()
            .map_err(|_| anyhow::anyhow!("extensions pool lock poisoned"))?;
        Ok(slots.get(account).is_some_and(|s| Arc::ptr_eq(s, slot)))
    }

    // The caller holds the registry lock, preventing new admissions.
    pub(crate) fn close_all(&self) {
        let slots = {
            let mut slots = self
                .slots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.removal_generation.fetch_add(1, Ordering::Relaxed);
            std::mem::take(&mut *slots)
        };
        for (_, slot) in slots {
            slot.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
        }
    }

    // The caller holds the registry lock. Detach first to fence queued users,
    // then wait for an active operation before allowing removal to commit.
    pub(crate) fn evict(&self, account: &str) {
        let slot = {
            let mut slots = self
                .slots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.removal_generation.fetch_add(1, Ordering::Relaxed);
            slots.remove(account)
        };
        if let Some(slot) = slot {
            slot.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
        }
    }
}

fn file_identity(path: &Path) -> Result<Option<FileIdentity>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    ensure!(
        meta.is_file() && !wechat_platform::is_link(&meta),
        "database family must contain regular files"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid has no arguments or memory requirements.
        ensure!(
            meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o077 == 0,
            "database family must be private"
        );
        Ok(Some((meta.dev(), meta.ino())))
    }
    #[cfg(not(unix))]
    {
        ensure!(
            wechat_platform::private_path(path)?,
            "database family must be private"
        );
        Ok(Some(()))
    }
}

fn companion_identities(path: &Path) -> Result<CompanionIdentities> {
    let mut identities = [None; COMPANIONS.len()];
    for (identity, name) in identities.iter_mut().zip(COMPANIONS) {
        *identity = file_identity(&path.with_file_name(name))?;
    }
    Ok(identities)
}

#[cfg(unix)]
fn detach_stale_companions(
    path: &Path,
    replaced: CompanionIdentities,
    current: CompanionIdentities,
) -> Result<()> {
    let stale = current.map(|identity| identity.is_some() && replaced.contains(&identity));
    if !stale.iter().any(|&s| s) {
        return Ok(());
    }
    // Never replay an old WAL against a new main file, or silently discard it.
    // Leave companions that arrived with the replacement alone.
    let parent = path.parent().context("extension database needs a parent")?;
    let preserved = wechat_platform::private_tempdir_in(parent, ".extensions-orphaned-")?.keep();
    for (name, stale) in COMPANIONS.into_iter().zip(stale) {
        if stale {
            fs::rename(path.with_file_name(name), preserved.join(name))?;
        }
    }
    wechat_platform::sync_dir(&preserved)?;
    wechat_platform::sync_dir(parent)?;
    Ok(())
}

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
    // Legacy Alpha used versions 16–18 for extensions, before upstream's v16–v18.
    if !table_exists(db, "message_forwards")? {
        db.execute_batch(include_str!(
            "../migrations/account/V016__message_forwards.sql"
        ))?;
    } else {
        db.prepare("SELECT operation_id, key_hash, request_hash, phase, step, encrypted_request, encrypted_receipts FROM message_forwards LIMIT 0")
            .context("unsupported account sidecar schema")?;
    }
    if !table_exists(db, "moment_comments")? {
        db.execute_batch(include_str!(
            "../migrations/account/V017__moment_comments.sql"
        ))?;
    } else {
        db.prepare("SELECT operation_id, key_hash, request_hash, phase, client_id, encrypted_request FROM moment_comments LIMIT 0")
            .context("unsupported account sidecar schema")?;
    }
    if !table_exists(db, "moment_posts")? {
        db.execute_batch(include_str!("../migrations/account/V018__moment_posts.sql"))?;
    } else {
        db.prepare("SELECT operation_id, key_hash, request_hash, phase, in_flight, client_id, source_ids, encrypted_request FROM moment_posts LIMIT 0")
            .context("unsupported account sidecar schema")?;
    }
    let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if version != operations::ACCOUNT_SCHEMA_VERSION {
        db.pragma_update(None, "user_version", operations::ACCOUNT_SCHEMA_VERSION)?;
    }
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

    // Callers have checked registration and hold the account's extensions slot.
    fn extensions_db(&self, account: &str) -> Result<CachedExtensions> {
        let path = self.extensions_path(account)?;
        let parent = path.parent().context("extension database needs a parent")?;
        wechat_platform::private_dir(parent)?;
        match fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                ensure!(
                    companion_identities(&path)?.iter().all(Option::is_none),
                    "cannot create extension database with orphaned SQLite companions"
                );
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
        let identity = file_identity(&path)?.context("extension database disappeared")?;
        let mut db =
            Connection::open_with_flags(&path, OpenFlags::SQLITE_OPEN_READ_WRITE | NOFOLLOW)?;
        db.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
        ensure!(
            file_identity(&path)? == Some(identity),
            "extension database changed during open"
        );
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
        Ok(CachedExtensions {
            companions: companion_identities(&path)?,
            path,
            identity,
            migrated: false,
            conn: db,
        })
    }

    fn extensions_entry<'a>(
        &self,
        account: &str,
        slot: &'a mut Option<CachedExtensions>,
    ) -> Result<&'a mut CachedExtensions> {
        if let Some(cached) = slot.as_ref() {
            let current = (|| {
                let path = self.extensions_path(account)?;
                Ok(if path == cached.path {
                    Some((file_identity(&path)?, companion_identities(&path)?))
                } else {
                    None
                })
            })();
            match current {
                Ok(Some((identity, companions)))
                    if identity == Some(cached.identity)
                        && companions == cached.companions
                        && cached.migrated => {}
                Ok(current) => {
                    #[cfg(unix)]
                    if let Some((identity, companions)) = current {
                        if identity != Some(cached.identity) {
                            // Keep the old identity available for a retry if a
                            // rename fails. Close cannot checkpoint it afterward.
                            detach_stale_companions(&cached.path, cached.companions, companions)?;
                        }
                    }
                    #[cfg(not(unix))]
                    let _ = current;
                    slot.take();
                }
                Err(error) => {
                    slot.take();
                    return Err(error);
                }
            }
        }
        if slot.is_none() {
            *slot = Some(self.extensions_db(account)?);
        }
        Ok(slot.as_mut().expect("extensions connection cached"))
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
            ensure!(!snapshot.closed.load(Ordering::Acquire), "store is closed");
            if db.is_none() {
                // No extension file existed when this snapshot was pinned.
                let empty = Connection::open_in_memory()?;
                empty.execute_batch(SCHEMA)?;
                empty.pragma_update(None, "query_only", true)?;
                *db = Some(empty);
            }
            return f(db.as_mut().expect("extensions snapshot initialized"));
        }
        let slot = loop {
            let generation = self.extensions.removal_generation.load(Ordering::Relaxed);
            {
                let mut guard = self.registry()?;
                guard.require_registered(account)?;
            }
            // A removal between the registry check and slot lookup must not
            // let an already admitted caller recreate a removed account's slot.
            if let Some(slot) = self.extensions.slot(account, Some(generation))? {
                break slot;
            }
        };
        let mut entry = slot
            .lock()
            .map_err(|_| anyhow::anyhow!("account extensions lock poisoned"))?;
        ensure!(
            self.extensions.is_current(account, &slot)?,
            "account not found"
        );
        let cached = self.extensions_entry(account, &mut entry)?;
        if !cached.migrated {
            // An extension method can be the first account operation after an
            // upgrade. Make old records visible before accepting new writes.
            if !has_migrated(&cached.conn)? {
                Self::migrate_legacy_extensions_from_control(
                    &self.account_dir(account)?.join("agent/control.sqlite"),
                    &mut cached.conn,
                )?;
            }
            cached.companions = companion_identities(&cached.path)?;
            cached.migrated = true;
        }
        let result = f(&mut cached.conn);
        if !cached.conn.is_autocommit() {
            // The old per-call connection would have rolled this back on close.
            entry.take();
        }
        result
    }

    // The original sidecar has passed scratch admission. Reserve its writer
    // lock so nothing can change between the read-only copy and the drop.
    pub(crate) fn migrate_and_strip_legacy_extensions(
        &self,
        account: &str,
        path: &Path,
        db: &mut Connection,
    ) -> Result<()> {
        let slot = self
            .extensions
            .slot(account, None)?
            .expect("unchecked slot lookup");
        let mut entry = slot
            .lock()
            .map_err(|_| anyhow::anyhow!("account extensions lock poisoned"))?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        ensure!(
            is_legacy_alpha_control_schema(&tx, version)?,
            "legacy account sidecar schema changed during admission"
        );
        let cached = self.extensions_entry(account, &mut entry)?;
        cached.migrated = false;
        Self::migrate_legacy_extensions_from_control(path, &mut cached.conn)
            .context("could not migrate legacy account extensions; control tables preserved")?;
        ensure!(
            has_migrated(&cached.conn)?,
            "legacy extension copy not committed; control tables preserved"
        );
        cached.companions = companion_identities(&cached.path)?;
        strip_tables(&tx)?;
        tx.commit()?;
        cached.migrated = true;
        Ok(())
    }

    fn migrate_legacy_extensions_from_control(
        control_path: &Path,
        dest: &mut Connection,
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

        // The copy must survive power loss before the other database can drop
        // its tables. Use FULL for this write only; normal opens use NORMAL.
        dest.pragma_update(None, "synchronous", "FULL")?;
        let result = (|| -> Result<()> {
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
            Ok(())
        })();
        let restore = dest.pragma_update(None, "synchronous", "NORMAL");
        result?;
        restore?;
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
        db.execute_batch(
            "DROP TABLE extensions_meta; \
             DROP TABLE IF EXISTS message_forwards; \
             DROP TABLE IF EXISTS moment_comments; \
             DROP TABLE IF EXISTS moment_posts;",
        )?;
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
        assert_eq!(version(&db)?, operations::ACCOUNT_SCHEMA_VERSION);
        assert!(table_exists(&db, "message_forwards")?);
        assert!(table_exists(&db, "moment_comments")?);
        assert!(table_exists(&db, "moment_posts")?);
        for table in LEGACY_TABLES {
            assert!(!table_exists(&db, table)?, "{table}");
        }
        Ok(())
    }

    #[test]
    fn extension_connection_is_reused_without_holding_registry_lock() -> Result<()> {
        let (_temp, store, _, _) = fixture()?;
        store.with_extensions_db(ACCOUNT, |db| {
            assert!(store.db.try_lock().is_ok());
            assert!(db.db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE)?);
            let trusted: bool = db.pragma_query_value(None, "trusted_schema", |r| r.get(0))?;
            assert!(!trusted);
            db.execute_batch("CREATE TEMP TABLE connection_probe(value TEXT NOT NULL);")?;
            db.execute(
                "INSERT INTO connection_probe VALUES ('same connection')",
                [],
            )?;
            Ok(())
        })?;
        store.save_mcp_settings(
            ACCOUNT,
            &McpAccountSettings {
                local_token: "saved".into(),
                ..Default::default()
            },
        )?;
        store.with_extensions_db(ACCOUNT, |db| {
            let probe: String =
                db.query_row("SELECT value FROM connection_probe", [], |r| r.get(0))?;
            let token: String =
                db.query_row("SELECT local_token FROM mcp_settings", [], |r| r.get(0))?;
            assert_eq!(probe, "same connection");
            assert_eq!(token, "saved");
            Ok(())
        })
    }

    #[cfg(unix)]
    #[test]
    fn extension_connection_recovers_from_replaced_and_removed_main_file() -> Result<()> {
        let (_temp, store, _, extensions) = fixture()?;
        store.save_mcp_settings(
            ACCOUNT,
            &McpAccountSettings {
                local_token: "old WAL".into(),
                ..Default::default()
            },
        )?;
        assert!(fs::metadata(extensions.with_file_name(COMPANIONS[0]))?.len() > 32);
        let old_identity = file_identity(&extensions)?;
        let replacement = extensions.with_file_name("replacement.sqlite");
        wechat_platform::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&replacement)?;
        let db = Connection::open(&replacement)?;
        db.execute_batch(SCHEMA)?;
        db.execute(
            "INSERT INTO mcp_settings(singleton,local_token,updated_at) VALUES(1,'replacement','date')",
            [],
        )?;
        drop(db);
        fs::rename(&replacement, &extensions)?;
        assert_ne!(file_identity(&extensions)?, old_identity);
        assert_eq!(
            store.load_mcp_settings(ACCOUNT)?.unwrap().local_token,
            "replacement"
        );

        fs::remove_file(&extensions)?;
        assert!(store.load_mcp_settings(ACCOUNT)?.is_none());
        assert!(extensions.is_file());
        store.save_mcp_settings(ACCOUNT, &McpAccountSettings::default())?;
        assert!(store.load_mcp_settings(ACCOUNT)?.is_some());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn cached_extensions_still_reject_insecure_database_families() -> Result<()> {
        use std::os::unix::fs::{symlink, PermissionsExt};

        let (_temp, store, _, extensions) = fixture()?;
        store.load_mcp_settings(ACCOUNT)?;
        fs::set_permissions(&extensions, fs::Permissions::from_mode(0o644))?;
        assert!(store.load_mcp_settings(ACCOUNT).is_err());
        fs::set_permissions(&extensions, fs::Permissions::from_mode(0o600))?;
        store.load_mcp_settings(ACCOUNT)?;

        let journal = extensions.with_file_name(COMPANIONS[2]);
        symlink(&extensions, &journal)?;
        assert!(store.load_mcp_settings(ACCOUNT).is_err());
        assert!(fs::symlink_metadata(&journal)?.is_symlink());
        fs::remove_file(journal)?;
        store.load_mcp_settings(ACCOUNT)?;
        Ok(())
    }

    #[test]
    fn removal_clears_the_slot_even_when_a_caller_still_holds_it() -> Result<()> {
        let (_temp, store, _, _) = fixture()?;
        store.load_mcp_settings(ACCOUNT)?;
        let slot = store.extensions.slot(ACCOUNT, None)?.unwrap();
        let generation = store.extensions.removal_generation.load(Ordering::Relaxed);
        assert!(slot.lock().unwrap().is_some());
        store.remove_account(ACCOUNT)?;
        assert!(slot.lock().unwrap().is_none());
        assert!(!store.extensions.is_current(ACCOUNT, &slot)?);
        assert!(store.extensions.slot(ACCOUNT, Some(generation))?.is_none());
        assert!(store.load_mcp_settings(ACCOUNT).is_err());
        assert!(store.extensions.slots.lock().unwrap().is_empty());
        Ok(())
    }

    #[test]
    fn batch_mentions_roll_back_on_sql_error_and_merge_and_trim_on_success() -> Result<()> {
        let (_temp, store, _, _) = fixture()?;
        let record = |server_id, created_at| NewMentionRecord {
            thread_id: "group",
            server_id,
            message_id: None,
            sender_id: None,
            mention_kind: "all",
            summary: "",
            created_at,
            source: "wcdb",
        };
        store.with_extensions_db(ACCOUNT, |db| {
            db.execute_batch(
                "CREATE TEMP TRIGGER fail_mention BEFORE INSERT ON mention_records
                 WHEN NEW.server_id='fail' BEGIN SELECT RAISE(ABORT, 'fixture failure'); END;",
            )?;
            Ok(())
        })?;
        let error = store
            .upsert_mention_records_batch(ACCOUNT, &[record("first", 1), record("fail", 2)])
            .unwrap_err();
        assert!(error.to_string().contains("fixture failure"));
        assert_eq!(
            store
                .list_mention_records(ACCOUNT, &MentionQuery::default())?
                .total,
            0
        );

        let ids: Vec<_> = (0..=MAX_MENTION_RECORDS).map(|id| id.to_string()).collect();
        let mut items: Vec<_> = (0..=MAX_MENTION_RECORDS)
            .zip(&ids)
            .map(|(time, id)| record(id, time))
            .collect();
        items.push(NewMentionRecord {
            mention_kind: "direct",
            summary: "merged",
            sender_id: Some("sender"),
            ..record(ids.last().unwrap(), MAX_MENTION_RECORDS)
        });
        assert_eq!(
            store.upsert_mention_records_batch(ACCOUNT, &items)?,
            items.len()
        );
        let page = store.list_mention_records(ACCOUNT, &MentionQuery::default())?;
        assert_eq!(page.total, MAX_MENTION_RECORDS);
        assert_eq!(page.items[0].server_id, *ids.last().unwrap());
        assert_eq!(page.items[0].mention_kind, "direct");
        assert_eq!(page.items[0].summary, "merged");
        assert_eq!(page.items[0].sender_id.as_deref(), Some("sender"));
        store.with_extensions_db(ACCOUNT, |db| {
            let min: i64 =
                db.query_row("SELECT min(created_at) FROM mention_records", [], |r| {
                    r.get(0)
                })?;
            assert_eq!(min, 1);
            Ok(())
        })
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
    fn unknown_v16_to_v18_is_rejected_even_with_one_legacy_marker() -> Result<()> {
        let (_temp, store, control, extensions) = fixture()?;
        store.runtime(ACCOUNT, "unused")?;
        let db = Connection::open(&control)?;
        for (expected_version, sql) in [
            (16, "DROP TABLE message_forwards; PRAGMA user_version=16;"),
            (16, "CREATE TABLE recalled_snapshots(unrelated TEXT);"),
            (
                17,
                "DROP TABLE recalled_snapshots; DROP TABLE moment_comments; PRAGMA user_version=17;",
            ),
            (18, "DROP TABLE moment_posts; PRAGMA user_version=18;"),
        ] {
            db.execute_batch(sql)?;
            let error = store.runtime(ACCOUNT, "unused").unwrap_err();
            assert!(
                format!("{error:#}").contains("unsupported account sidecar schema"),
                "{error:#}"
            );
            assert_eq!(version(&db)?, expected_version);
            assert!(!extensions.exists());
        }
        Ok(())
    }

    #[test]
    fn genuine_upstream_v16_and_v17_migrate_to_v18_without_extensions_db() -> Result<()> {
        for (start_version, drop_sql) in [
            (
                16,
                "DROP TABLE moment_comments; DROP TABLE moment_posts; PRAGMA user_version=16;",
            ),
            (17, "DROP TABLE moment_posts; PRAGMA user_version=17;"),
        ] {
            let (_temp, store, control, extensions) = fixture()?;
            store.put_runtime(ACCOUNT, "ordinary-state", b"kept")?;
            {
                let db = Connection::open(&control)?;
                db.execute_batch(drop_sql)?;
                assert_eq!(version(&db)?, start_version);
            }
            let root = store.root.clone();
            drop(store);
            let reopened = Store::open_existing(&root)?;
            assert_eq!(
                reopened.runtime(ACCOUNT, "ordinary-state")?.as_deref(),
                Some(b"kept".as_slice())
            );
            assert_upstream_control(&control)?;
            assert!(!extensions.exists());
        }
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
