//! Alpha extensions to the daemon router and its existing resources.
use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result};
use axum::{
    extract::{Extension, Request, State},
    http::{Method, StatusCode},
    response::{
        sse::{Event, KeepAlive},
        IntoResponse, Response, Sse,
    },
    Json, Router,
};
use serde_json::{json, Value};
use tokio::sync::Semaphore;
use wechat_core::Core;
use wechat_wcdb_sync::WcdbSyncManager;

use super::{chatlog_routes, checked, contracts, mcp, ApiError, ApiResult, App, Claims};

#[derive(Clone)]
pub(crate) struct AlphaState {
    pub wcdb_sync: Arc<WcdbSyncManager>,
    pub wcdb_readiness_slots: Arc<Semaphore>,
}

impl AlphaState {
    pub(crate) fn new(core: &Arc<Core>) -> Self {
        let state = Self {
            wcdb_sync: Arc::new(WcdbSyncManager::new()),
            wcdb_readiness_slots: Arc::new(Semaphore::new(2)),
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            state
                .wcdb_sync
                .resume_enabled_watchers(core.store.clone(), |account| {
                    core.profile_username(account).ok().flatten()
                });
        }
        state
    }
}

pub(crate) fn merge_routes(router: Router<App>) -> Router<App> {
    router.merge(chatlog_routes::routes()).merge(mcp::routes())
}

pub(super) fn error_code(message: &str) -> Option<ApiError> {
    let (status, code) = match message {
        "wcdb_source_not_allowed" => (StatusCode::BAD_REQUEST, "wcdb_source_not_allowed"),
        "wcdb_profile_not_configured" => (StatusCode::CONFLICT, "wcdb_profile_not_configured"),
        "invalid_image_key" => (StatusCode::BAD_REQUEST, "invalid_image_key"),
        _ => return None,
    };
    Some(ApiError(status, code))
}

pub(super) fn is_public_request(request: &Request) -> bool {
    request.method() == Method::OPTIONS && request.uri().path() == "/mcp"
}

pub(super) fn authenticate_token(app: &App, request: &Request, token: &str) -> Option<Claims> {
    if request.uri().path() == "/mcp" {
        mcp::authenticate_mcp_token(app, token)
    } else {
        None
    }
}

pub(super) async fn accounts(
    State(app): State<App>,
    Extension(c): Extension<Claims>,
) -> ApiResult<Json<Value>> {
    c.require(None, "read")?;
    tokio::task::spawn_blocking(move || -> ApiResult<_> {
        let records = app.core.store.accounts()?;
        let mut items = vec![];
        for account in records {
            if c.require(Some(&account.id), "read").is_ok() {
                items.push(app.core.account_status(&account.id)?);
            }
        }
        Ok(Json(json!({"items":items})))
    })
    .await
    .map_err(|_| ApiError(StatusCode::INTERNAL_SERVER_ERROR, "worker_failed"))?
}

/// Add first-page mirror results without changing profile cursor semantics.
pub(super) fn messages_with_wcdb(
    core: &Core,
    account: &str,
    thread: Option<&str>,
    q: &wechat_core::CatalogQuery,
    include_head: bool,
) -> Result<Value> {
    use wechat_wcdb_sync::WcdbSyncStore;
    let search = q.search.as_deref().filter(|s| !s.trim().is_empty());
    let profile = core.catalog_page(account, "messages", thread, q);
    if q.cursor.is_some()
        || q.thread_kind.is_some()
        || (!include_head && search.is_none())
        || !WcdbSyncStore::exists_for_account(&core.store.root, account)
    {
        return profile;
    }

    let limit = q.limit.unwrap_or(50);
    let mirror = WcdbSyncStore::open_for_account(&core.store.root, account)?;
    let mut page = match profile {
        Ok(page) => page,
        Err(e) if e.to_string() == "profile_keys_missing" => json!({
            "items": [], "nextCursor": null, "sourceGeneration": "wcdb",
            "coverage": {"partial": true, "databases": []}
        }),
        Err(e) => return Err(e),
    };
    let hits = match (search, thread) {
        (Some(search), _) => mirror.search_native_messages(thread, search, limit)?,
        (None, Some(thread)) => mirror.native_messages_for_thread(thread, limit)?,
        (None, None) => return Ok(page),
    };
    if hits.is_empty() {
        return Ok(page);
    }
    let own = core.profile_username(account)?;
    let items = page["items"]
        .as_array_mut()
        .context("invalid message page")?;
    let mut seen: std::collections::BTreeSet<(String, String)> = items
        .iter()
        .filter_map(|item| {
            Some((
                item["threadId"].as_str()?.to_owned(),
                item["serverId"].as_str()?.to_owned(),
            ))
        })
        .collect();
    for msg in hits {
        if seen.insert((msg.thread_id.clone(), msg.server_id.clone())) {
            items.push(wcdb_message_value(account, own.as_deref(), msg)?);
        }
    }
    let created = |item: &Value| {
        item["createdAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
    };
    items.sort_by_cached_key(|item| std::cmp::Reverse(created(item)));
    items.truncate(limit);
    Ok(page)
}

fn wcdb_message_value(
    account: &str,
    own: Option<&str>,
    msg: wechat_wcdb_sync::NativeWcdbMessage,
) -> Result<Value> {
    let recall = msg.is_recalled.then(|| contracts::NativeRecallInfo {
        observed_at: msg.synced_at.clone(),
        recalled_at: None,
        replacement_text: None,
    });
    let direction = if own.is_some_and(|own| msg.sender_id.as_deref() == Some(own)) {
        "outgoing"
    } else {
        "incoming"
    };
    let mut value = serde_json::to_value(contracts::NativeMessage {
        id: format!("wcdb:{}:{}", msg.thread_id, msg.server_id),
        account_id: account.to_owned(),
        thread_id: msg.thread_id,
        server_id: Some(msg.server_id),
        sender_id: msg.sender_id,
        message_type: msg.message_type,
        app_message_type: msg.app_message_type,
        quote: None,
        link: None,
        location: None,
        // Mirror rows already contain a display body, not the original summary metadata.
        summary: None,
        chat_history: None,
        body: if recall.is_some() {
            Some("[Message recalled]".to_owned())
        } else {
            msg.body
        },
        recall,
        direction: Some(direction.to_owned()),
        created_at: chrono::DateTime::from_timestamp(msg.created_at, 0)
            .map(|time| time.to_rfc3339()),
        mentions: contracts::NativeMentions {
            state: "unknown".into(),
            user_ids: Vec::new(),
            self_mention: None,
            all: None,
            source: None,
        },
        version: msg.synced_at,
        media: Vec::new(),
    })?;
    value["source"] = json!("wcdb");
    Ok(value)
}

pub(super) async fn wcdb_message(app: &App, a: String, id: String) -> ApiResult<Json<Value>> {
    use wechat_wcdb_sync::WcdbSyncStore;

    let value = app
        .core
        .read(&a.clone(), move |core| {
            let Some((thread_id, server_id)) = id["wcdb:".len()..].rsplit_once(':') else {
                return Ok(None);
            };
            if thread_id.trim().is_empty()
                || server_id.is_empty()
                || !WcdbSyncStore::exists_for_account(&core.store.root, &a)
            {
                return Ok(None);
            }
            let mirror = WcdbSyncStore::open_for_account(&core.store.root, &a)?;
            let Some(msg) = mirror.find_native_message(Some(thread_id), server_id)? else {
                return Ok(None);
            };
            let own = core.profile_username(&a).ok().flatten();
            Ok(Some(wcdb_message_value(&a, own.as_deref(), msg)?))
        })
        .await
        .map_err(ApiError::from)?;
    checked::<contracts::NativeMessage>(value.ok_or(ApiError(StatusCode::NOT_FOUND, "not_found"))?)
}

pub(super) async fn avatar(app: &App, a: String, id: String) -> ApiResult<Response> {
    let core_res = app.core.contact_account(&a).avatar(&id).await;
    let (media_type, bytes) = match core_res {
        Ok(media) => (media.media_type, media.bytes),
        Err(primary_err) => {
            let store = app.core.store.clone();
            let sync_mgr = app.alpha.wcdb_sync.clone();
            let own = app.core.profile_username(&a).ok().flatten();
            let acc = a.clone();
            let user = id.clone();
            let fallback =
                tokio::task::spawn_blocking(move || sync_mgr.load_avatar(store, &acc, own, &user))
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .flatten();
            match fallback {
                Some(pair) => pair,
                None => return Err(ApiError::from(primary_err)),
            }
        }
    };
    Ok((
        [
            ("content-type", media_type),
            ("cache-control", "private, max-age=3600".into()),
        ],
        bytes,
    )
        .into_response())
}

pub(super) fn event_stream(app: App, c: Claims, a: String, mut after: i64) -> Response {
    let notify = Arc::new(tokio::sync::Notify::new());
    let subscription = app.core.store.subscribe_control_changes(Arc::new({
        let account = a.clone();
        let notify = notify.clone();
        move |changed_account| {
            if changed_account == account {
                notify.notify_one();
            }
        }
    }));
    let events = async_stream::stream! {
        let _sub = subscription;
        let _running = app.core.loop_running(wechat_core::LoopKind::EventStream);
        let mut last_epoch = None;
        let mut last_check = tokio::time::Instant::now();
        let mut has_more = false;
        let fallback = Duration::from_secs(15);
        yield Ok::<_,std::convert::Infallible>(Event::default().comment("connected"));
        loop {
            let pass = app.core.loop_pass(wechat_core::LoopKind::EventStream);
            if app.core.stopping.load(std::sync::atomic::Ordering::SeqCst) || !c.valid(&app.core.store) {
                break;
            }
            let notified = notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            let current_epoch = app.core.store.control_epoch(&a);
            if has_more || last_epoch != Some(current_epoch) || last_check.elapsed() >= fallback {
                match app.core.store.events(&a, after, 100) {
                    Ok(items) => {
                        last_epoch = Some(current_epoch);
                        last_check = tokio::time::Instant::now();
                        has_more = items.len() == 100;
                        for item in items {
                            after = item.cursor.parse().unwrap_or(after);
                            yield Ok(Event::default().id(&item.cursor).json_data(&item).expect("serializable event"));
                        }
                        if has_more {
                            continue;
                        }
                    }
                    Err(_) => {
                        yield Ok(Event::default().event("error").data("{\"error\":{\"code\":\"event_cursor_expired\"}}"));
                        break;
                    }
                }
            }
            // Recheck authorization and shutdown sooner than the database fallback.
            drop(pass);
            let wait = Duration::from_secs(5).min(fallback.saturating_sub(last_check.elapsed()));
            let _ = tokio::time::timeout(wait, notified).await;
        }
    };
    Sse::new(events)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

#[cfg(test)]
pub(crate) mod wcdb_test_support {
    use super::*;
    use crate::router;
    use wechat_store::Store;
    use wechat_wcdb_sync::{NativeWcdbMessage, WcdbSyncConfig, WcdbSyncStore};

    const ACCOUNT: &str = "one";
    const THREAD: &str = "sample-peer";
    pub(crate) const TOKEN: &str = "synthetic-owner-for-wcdb-tests";
    // MD5 of THREAD; use uppercase hex to exercise case-insensitive table matching.
    const THREAD_TABLE: &str = "Msg_492B1489F8F784D6CCB4737B50C6CCED";

    pub(crate) fn fixture(profile: bool) -> (tempfile::TempDir, Arc<Core>, Router) {
        let tmp = tempfile::tempdir().unwrap();
        let store = Arc::new(Store::open(&tmp.path().join("data")).unwrap());
        let account = store.create_account(ACCOUNT).unwrap();
        if profile {
            use wechat_profile::SqlValue::{Integer, Null, Text};
            let (location, keys, _) =
                wechat_profile::initialize_profile(&account.profile_path, &[42; 32]).unwrap();
            let keyfile = store.root.join("accounts/one/agent/profile-keys.json");
            keys.write_new(&keyfile).unwrap();
            store.set_keys_file(ACCOUNT, &keyfile).unwrap();
            for (sid, time, body) in [(11, 100, "search match"), (33, 500, "newer profile row")] {
                wechat_profile::apply_message_projection(
                    &location,
                    &keys,
                    &wechat_profile::MessageProjection {
                        peer: THREAD.into(),
                        sender: THREAD.into(),
                        from: THREAD.into(),
                        to: "fixture-owner".into(),
                        server_message_id: sid.to_string(),
                        fields: [
                            ("local_type", Integer("1".into())),
                            ("sort_seq", Integer(time.to_string())),
                            ("create_time", Integer(time.to_string())),
                            ("status", Integer("2".into())),
                            ("upload_status", Null),
                            ("download_status", Null),
                            ("server_seq", Null),
                            ("origin_source", Null),
                            ("source", Null),
                            ("message_content", Text(body.into())),
                            ("compress_content", Null),
                            ("WCDB_CT_message_content", Integer("0".into())),
                            ("WCDB_CT_source", Integer("0".into())),
                        ]
                        .into_iter()
                        .map(|(k, v)| (k.to_owned(), v))
                        .collect(),
                        packed_other_fields: Vec::new(),
                    },
                    &wechat_profile::WriteOptions {
                        exclusive_ownership_confirmed: true,
                        allow_plaintext: false,
                        durable_intent_id: format!("wcdb-test-{sid}"),
                    },
                )
                .unwrap();
            }
        }
        let mirror = WcdbSyncStore::open_for_account(&store.root, ACCOUNT).unwrap();
        mirror
            .save_config(&WcdbSyncConfig {
                enabled: false,
                native_data_dir: tmp.path().display().to_string(),
                keys_file: tmp.path().join("keys.json").display().to_string(),
                poll_interval_ms: 1000,
            })
            .unwrap();
        let native = |sid: i64, time: i64, body: &str| -> NativeWcdbMessage {
            serde_json::from_value(json!({
                "threadId": THREAD, "serverId": sid.to_string(), "localId": sid,
                "dbShard": "message/message_0.db", "tableName": THREAD_TABLE,
                "senderId": THREAD, "type": 1, "body": body, "isRecalled": false,
                "createdAt": time, "syncedAt": "1970-01-01T00:10:00Z"
            }))
            .unwrap()
        };
        mirror
            .upsert_shard_batch(
                &[
                    native(11, 100, "search match"),
                    native(22, 101, "search mirror only"),
                ],
                &[],
            )
            .unwrap();
        let core = Core::new(store, None).unwrap();
        let app = router(core.clone(), TOKEN);
        (tmp, core, app)
    }

    async fn get_response(app: &Router, path: &str) -> Response {
        use axum::body::Body;
        use tower::ServiceExt;
        app.clone()
            .oneshot(
                Request::builder()
                    .uri(path)
                    .header("authorization", format!("Bearer {TOKEN}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
    }

    pub(crate) async fn get(app: &Router, path: &str) -> Value {
        use http_body_util::BodyExt;
        let response = get_response(app, path).await;
        let status = response.status();
        let body: Value =
            serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    #[tokio::test]
    async fn wcdb_archive_search_merges_and_validates_message_contract() {
        let (_tmp, _core, app) = fixture(true);
        let body = get(&app, "/v1/accounts/one/messages?search=search&limit=5").await;
        let valid: contracts::NativePage<contracts::NativeMessage> =
            serde_json::from_value(body.clone()).unwrap();
        assert_eq!(valid.items.len(), 2);
        assert_eq!(body["items"][0]["id"], "wcdb:sample-peer:22");
        assert_eq!(body["items"][0]["source"], "wcdb");
        assert_eq!(body["items"][1]["serverId"], "11");
        assert!(body["items"][1].get("source").is_none());
    }

    #[tokio::test]
    async fn wcdb_thread_search_returns_only_scoped_hits_and_leaves_plain_load_unchanged() {
        let (_tmp, core, app) = fixture(true);
        let mirror = WcdbSyncStore::open_for_account(&core.store.root, ACCOUNT).unwrap();
        let mut other_thread = mirror
            .find_native_message(Some(THREAD), "22")
            .unwrap()
            .unwrap();
        other_thread.thread_id = "other-peer".into();
        other_thread.table_name = "Msg_7a17a5465ee12dc571b122aad0236720".into();
        mirror.upsert_shard_batch(&[other_thread], &[]).unwrap();

        let path = "/v1/accounts/one/threads/sample-peer/messages";
        let search = get(&app, &format!("{path}?query=search")).await;
        let hits = search["items"].as_array().unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0]["id"], "wcdb:sample-peer:22");
        assert_eq!(hits[0]["source"], "wcdb");
        assert_eq!(hits[1]["serverId"], "11");

        let plain = get(&app, path).await;
        let messages = plain["items"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["serverId"], "33");
        assert_eq!(messages[1]["serverId"], "11");
        assert!(messages.iter().all(|row| row.get("source").is_none()));
    }

    #[tokio::test]
    async fn wcdb_message_detail_returns_mirrored_message_or_not_found() {
        let (_tmp, _core, app) = fixture(false);
        let body = get(&app, "/v1/accounts/one/messages/wcdb:sample-peer:22").await;
        assert_eq!(body["id"], "wcdb:sample-peer:22");
        assert_eq!(body["threadId"], "sample-peer");
        assert_eq!(body["serverId"], "22");

        let response =
            get_response(&app, "/v1/accounts/one/messages/wcdb:sample-peer:999999").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }
}

#[cfg(test)]
mod event_tests {
    use super::*;
    use axum::body::Body;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    use crate::tests::{setup, OWNER};

    #[tokio::test]
    async fn event_stream_wakes_and_drains_more_than_one_page() {
        let (_temp, core, app) = setup();
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/v1/accounts/one/events/stream?after=0")
                    .header("authorization", format!("Bearer {OWNER}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let mut body = response.into_body();
        body.frame().await.unwrap().unwrap();

        // Poll once to put the stream to sleep before writing any events.
        tokio::select! {
            biased;
            _ = body.frame() => panic!("quiet event stream did not wait"),
            _ = std::future::ready(()) => {}
        }
        for _ in 0..101 {
            core.store
                .append_event(
                    "one",
                    &wechat_store::Diagnostic::new(
                        wechat_store::EventKind::AccountPush,
                        Value::Null,
                    ),
                )
                .unwrap();
        }
        tokio::time::timeout(Duration::from_secs(2), async {
            for id in 1..=101 {
                let data = body.frame().await.unwrap().unwrap().into_data().unwrap();
                let text = std::str::from_utf8(&data).unwrap();
                assert!(
                    text.lines().any(|line| line == format!("id: {id}")),
                    "{text}"
                );
            }
        })
        .await
        .unwrap();
    }
}
