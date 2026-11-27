//! Local, user-initiated official-app preparation. Events contain no key material.
use crate::{Active, Desktop};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    io::Write,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::{ipc::Channel, State};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio_util::sync::CancellationToken;

static CANCEL: std::sync::Mutex<Option<(String, CancellationToken)>> = std::sync::Mutex::new(None);

static RUNNING: AtomicBool = AtomicBool::new(false);
struct Running;
impl Drop for Running {
    fn drop(&mut self) {
        if let Ok(mut cancel) = CANCEL.lock() {
            *cancel = None;
        }
        RUNNING.store(false, Ordering::Release);
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Progress {
    stage: String,
    verified: usize,
    total: usize,
    image: bool,
    #[serde(default)]
    candidate_count: usize,
    #[serde(default)]
    salt_matches: usize,
    #[serde(default)]
    failures: std::collections::BTreeMap<String, usize>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProfileReadiness {
    data_dir: String,
    state: String,
    verified: usize,
    total: usize,
    image_present: bool,
    image_verified: bool,
    wechat_running: bool,
    failures: std::collections::BTreeMap<String, usize>,
}

fn profile_slot(root: &std::path::Path, data_dir: &str) -> PathBuf {
    root.join("wcdb-profiles")
        .join(format!("{:x}", Sha256::digest(data_dir.as_bytes())))
}

fn prepared_slot(root: &std::path::Path, account: &str, data_dir: &str) -> PathBuf {
    let slot = profile_slot(root, data_dir);
    let legacy = root.join("accounts").join(account).join("agent");
    for dir in [&slot, &legacy] {
        let matches = std::fs::read(dir.join("wcdb_prepared.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|record| record["dataDir"].as_str() == Some(data_dir));
        if matches {
            return dir.clone();
        }
    }
    slot
}

fn helper() -> Result<(&'static str, tempfile::NamedTempFile), String> {
    let python = [
        "/opt/homebrew/bin/python3",
        "/usr/local/bin/python3",
        "/usr/bin/python3",
    ]
    .into_iter()
    .find(|p| std::path::Path::new(p).is_file())
    .ok_or("missing_python")?;
    let mut script = tempfile::NamedTempFile::new().map_err(|_| "helper_failed")?;
    script
        .write_all(include_bytes!("wechat_key_capture.py"))
        .map_err(|_| "helper_failed")?;
    Ok((python, script))
}

/// Verifies existing keys for one local profile without starting a capture or app.
#[tauri::command]
pub(crate) async fn desktop_wechat_profile_readiness(
    state: State<'_, Desktop>,
    account: String,
    data_dir: String,
) -> Result<ProfileReadiness, String> {
    static CHECKS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    let _permit = CHECKS.try_acquire().map_err(|_| "readiness_busy")?;
    let profiles = desktop_wechat_profiles(state.clone(), account.clone()).await?;
    if !profiles.contains(&data_dir) {
        return Err("invalid_profile".into());
    }
    let output = prepared_slot(&state.data, &account, &data_dir);
    let (python, script) = helper()?;
    let mut command = tokio::process::Command::new(python);
    command
        .arg("-u")
        .arg(script.path())
        .arg(&data_dir)
        .arg(output)
        .arg("--status")
        .kill_on_drop(true)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    let output = tokio::time::timeout(std::time::Duration::from_secs(20), command.output())
        .await
        .map_err(|_| "readiness_timeout")?
        .map_err(|_| "readiness_failed")?;
    if !output.status.success() || output.stdout.len() > 4096 {
        return Err("readiness_failed".into());
    }
    let result: ProfileReadiness =
        serde_json::from_slice(&output.stdout).map_err(|_| "readiness_failed")?;
    if result.data_dir != data_dir {
        return Err("invalid_profile".into());
    }
    Ok(result)
}

async fn local(state: &Desktop, account: &str) -> Result<std::sync::Arc<Active>, String> {
    if account.is_empty()
        || account.len() > 64
        || !account
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err("invalid_account".into());
    }
    let active = state
        .inner
        .lock()
        .await
        .active
        .clone()
        .filter(|a| a.connection.local)
        .ok_or("local_hub_required")?;
    let response = active
        .http
        .get(format!(
            "{}/v1/accounts",
            active.connection.endpoint.trim_end_matches('/')
        ))
        .bearer_auth(&*active.key)
        .send()
        .await
        .map_err(|_| "hub_unavailable")?
        .error_for_status()
        .map_err(|_| "hub_unavailable")?;
    let body: serde_json::Value = response.json().await.map_err(|_| "hub_unavailable")?;
    if !body["items"]
        .as_array()
        .is_some_and(|items| items.iter().any(|a| a["id"] == account))
    {
        return Err("invalid_account".into());
    }
    Ok(active)
}

/// Lists only the current user's standard macOS profiles, never another host.
#[tauri::command]
pub(crate) async fn desktop_wechat_profiles(
    state: State<'_, Desktop>,
    account: String,
) -> Result<Vec<String>, String> {
    tokio::time::timeout(std::time::Duration::from_secs(4), local(&state, &account))
        .await
        .map_err(|_| "hub_unavailable")??;
    let Some(home) = std::env::var_os("HOME") else {
        return Err("home_unavailable".into());
    };
    let root = PathBuf::from(home)
        .join("Library/Containers/com.tencent.xinWeChat/Data/Documents/xwechat_files");
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(_) => return Err("profile_discovery_failed".into()),
    };
    let mut paths = vec![];
    for entry in entries {
        let entry = entry.map_err(|_| "profile_discovery_failed")?;
        if entry
            .file_type()
            .map_err(|_| "profile_discovery_failed")?
            .is_dir()
            && entry.path().join("db_storage").is_dir()
        {
            paths.push(entry.path().to_string_lossy().into_owned());
        }
    }
    paths.sort();
    Ok(paths)
}

/// Captures locally with a private helper; caller must first obtain the user's consent.
#[tauri::command]
pub(crate) async fn desktop_capture_wechat_keys(
    state: State<'_, Desktop>,
    account: String,
    data_dir: String,
    capture_id: String,
    events: Channel<Progress>,
) -> Result<Progress, String> {
    local(&state, &account).await?;
    if !cfg!(target_os = "macos") {
        return Err("unsupported_platform".into());
    }
    let profiles = desktop_wechat_profiles(state.clone(), account.clone()).await?;
    if !profiles.contains(&data_dir) {
        return Err("invalid_profile".into());
    }
    if RUNNING
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Err("capture_busy".into());
    }
    let _running = Running;
    let cancel = CancellationToken::new();
    *CANCEL.lock().map_err(|_| "capture_busy")? = Some((capture_id, cancel.clone()));
    let (python, script) = helper()?;
    let output = profile_slot(&state.data, &data_dir);
    wechat_platform::private_dir(&output).map_err(|_| "unsafe_output")?;
    let mut child = tokio::process::Command::new(python)
        .arg("-u")
        .arg(script.path())
        .arg(data_dir)
        .arg(output)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|_| "helper_failed")?;
    let stdout = child.stdout.take().ok_or("helper_failed")?;
    let mut lines = BufReader::new(stdout).lines();
    let mut completed = None;
    // The helper owns its spawned app and has a 120-second deadline. Even if the
    // window closes, keep draining it until it has normally quit the official app.
    let mut cancelling = false;
    loop {
        let line = tokio::select! {
            _ = cancel.cancelled(), if !cancelling => {
                cancelling = true;
                if let Some(mut stdin) = child.stdin.take() { let _ = stdin.write_all(b"cancel\n").await; }
                continue;
            }
            line = lines.next_line() => line.map_err(|_| "helper_failed")?,
        };
        let Some(line) = line else {
            break;
        };
        if line.len() > 1024 {
            continue;
        }
        if let Ok(progress) = serde_json::from_str::<Progress>(&line) {
            if progress.stage == "complete" {
                completed = Some(progress.clone());
            }
            let _ = events.send(progress);
        }
    }
    let status = child.wait().await.map_err(|_| "helper_failed")?;
    if !status.success() {
        return Err("capture_incomplete".into());
    }
    completed.ok_or("capture_incomplete".into())
}

/// Cancels only the named preparation job; its helper still quits its own app.
#[tauri::command]
pub(crate) async fn desktop_cancel_wechat_capture(capture_id: String) -> Result<(), String> {
    if let Some((id, token)) = CANCEL.lock().map_err(|_| "capture_busy")?.as_ref() {
        if id == &capture_id {
            token.cancel();
        }
    }
    Ok(())
}

/// Enables the prepared files only after native sign-in proves the same account.
#[tauri::command]
pub(crate) async fn desktop_apply_wechat_keys(
    state: State<'_, Desktop>,
    account: String,
    data_dir: Option<String>,
) -> Result<(), String> {
    let active = local(&state, &account).await?;
    let agent = state.data.join("accounts").join(&account).join("agent");
    let source = match &data_dir {
        Some(dir) => {
            if !desktop_wechat_profiles(state.clone(), account.clone())
                .await?
                .contains(dir)
            {
                return Err("invalid_profile".into());
            }
            prepared_slot(&state.data, &account, dir)
        }
        None => agent.clone(),
    };
    let record: serde_json::Value = serde_json::from_slice(
        &std::fs::read(source.join("wcdb_prepared.json")).map_err(|_| "preparation_missing")?,
    )
    .map_err(|_| "preparation_invalid")?;
    let dir = record["dataDir"].as_str().ok_or("preparation_invalid")?;
    if data_dir
        .as_deref()
        .is_some_and(|requested| requested != dir)
    {
        return Err("profile_account_mismatch".into());
    }
    let response: serde_json::Value = active
        .http
        .get(format!(
            "{}/v1/accounts",
            active.connection.endpoint.trim_end_matches('/')
        ))
        .bearer_auth(&*active.key)
        .send()
        .await
        .map_err(|_| "hub_unavailable")?
        .error_for_status()
        .map_err(|_| "hub_unavailable")?
        .json()
        .await
        .map_err(|_| "hub_unavailable")?;
    let own = response["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|a| a["id"] == account && a["authenticated"] == true)
        })
        .and_then(|a| a["ownUsername"].as_str())
        .ok_or("sign_in_required")?;
    let name = std::path::Path::new(dir)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid_profile")?;
    if !same_account(own, name) {
        return Err("profile_account_mismatch".into());
    }
    if source != agent {
        let path = source.join("wcdb_image_key.json");
        let mut image_file = wechat_platform::OpenOptions::new()
            .read(true)
            .open(&path)
            .map_err(|_| "image_key_unavailable")?;
        if !wechat_platform::private_file(&image_file).map_err(|_| "image_key_unavailable")? {
            return Err("image_key_unavailable".into());
        }
        let mut image = zeroize::Zeroizing::new(Vec::new());
        use std::io::Read;
        std::io::Read::take(&mut image_file, 16385)
            .read_to_end(&mut image)
            .map_err(|_| "image_key_unavailable")?;
        if image.len() > 16384 {
            return Err("image_key_unavailable".into());
        }
        #[derive(Deserialize)]
        struct ImageBinding {
            data_dir: String,
        }
        if serde_json::from_slice::<ImageBinding>(&image)
            .map_err(|_| "image_key_unavailable")?
            .data_dir
            != dir
        {
            return Err("profile_account_mismatch".into());
        }
        // The serialized secret is copied to the account's existing private store;
        // it is never returned to the frontend or included in diagnostics.
        wechat_platform::private_dir(&agent).map_err(|_| "unsafe_output")?;
        let mut temp = wechat_platform::private_tempfile_in(&agent, ".wcdb-image-key-")
            .map_err(|_| "unsafe_output")?;
        temp.write_all(&image)
            .map_err(|_| "image_key_unavailable")?;
        temp.as_file()
            .sync_all()
            .map_err(|_| "image_key_unavailable")?;
        temp.persist(agent.join("wcdb_image_key.json"))
            .map_err(|_| "image_key_unavailable")?;
        wechat_platform::sync_dir(&agent).map_err(|_| "image_key_unavailable")?;
    }
    active
        .http
        .put(format!(
            "{}/v1/accounts/{}/wcdb-sync/config",
            active.connection.endpoint.trim_end_matches('/'),
            account
        ))
        .bearer_auth(&*active.key)
        .json(&serde_json::json!({
            "enabled": true, "nativeDataDir": dir,
            "keysFile": source.join("wcdb_all_keys.json").to_string_lossy(),
            "pollIntervalMs": 1000,
        }))
        .send()
        .await
        .map_err(|_| "hub_unavailable")?
        .error_for_status()
        .map_err(|_| "configuration_failed")?;
    Ok(())
}

fn same_account(own: &str, name: &str) -> bool {
    if own.is_empty() {
        return false;
    }
    own == name
        || name
            .strip_prefix(own)
            .and_then(|s| s.strip_prefix('_'))
            .is_some_and(|s| s.len() == 4 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_preserves_diagnostics_but_never_forwards_key_material() {
        let progress: Progress = serde_json::from_value(serde_json::json!({
            "stage": "waiting_database", "verified": 0, "total": 22, "image": false,
            "candidateCount": 3, "saltMatches": 2, "failures": {"invalidKey": 2},
            "key": "synthetic-secret-not-for-ui"
        }))
        .unwrap();
        let value = serde_json::to_value(progress).unwrap();
        assert_eq!(value["candidateCount"], 3);
        assert_eq!(value["saltMatches"], 2);
        assert_eq!(value["failures"]["invalidKey"], 2);
        assert!(value.get("key").is_none());
    }

    #[test]
    fn prepared_slots_keep_profiles_separate_and_preserve_legacy_binding() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let a = "/fixture/wxid_a";
        let b = "/fixture/wxid_b";
        assert_ne!(profile_slot(root, a), profile_slot(root, b));
        assert_eq!(profile_slot(root, a), profile_slot(root, a));
        let legacy = root.join("accounts/one/agent");
        std::fs::create_dir_all(&legacy).unwrap();
        std::fs::write(
            legacy.join("wcdb_prepared.json"),
            serde_json::json!({"dataDir": a}).to_string(),
        )
        .unwrap();
        assert_eq!(prepared_slot(root, "one", a), legacy);
        assert_eq!(prepared_slot(root, "one", b), profile_slot(root, b));
        let current = profile_slot(root, a);
        std::fs::create_dir_all(&current).unwrap();
        std::fs::write(
            current.join("wcdb_prepared.json"),
            serde_json::json!({"dataDir": a}).to_string(),
        )
        .unwrap();
        assert_eq!(prepared_slot(root, "one", a), current);
        assert_eq!(prepared_slot(root, "another", a), current);
    }

    #[test]
    fn profile_identity_is_exact_or_one_hex_suffix() {
        assert!(same_account("wxid_test", "wxid_test_0aF9"));
        assert!(same_account("wxid_test", "wxid_test"));
        assert!(!same_account("wxid_test", "wxid_test_other"));
        assert!(!same_account("wxid_test", "wxid_other_0aF9"));
        assert!(!same_account("", "_0000"));
    }
}
