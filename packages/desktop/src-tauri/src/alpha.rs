//! Desktop alpha state, commands and lifecycle hooks.
use std::{
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use anyhow::{bail, Context, Result};
use tauri::State;
use tokio::sync::OnceCell;
use zeroize::Zeroizing;

use crate::{credentials, hub, i18n, performance, preview_http, screenshot, Active, Desktop};

pub(crate) struct AlphaDesktop {
    pub performance: performance::PerformanceRuntime,
    pub media_previews: OnceCell<preview_http::Proxy>,
    pub screenshot: screenshot::ScreenshotController,
}

impl AlphaDesktop {
    pub(crate) fn new(startup_began: Instant) -> Self {
        Self {
            performance: performance::PerformanceRuntime::new(startup_began),
            media_previews: OnceCell::new(),
            screenshot: screenshot::ScreenshotController::default(),
        }
    }

    pub(crate) fn setup(app: &tauri::AppHandle, screenshot_enabled: bool) {
        #[cfg(target_os = "macos")]
        performance::start_sampling(app.clone());
        screenshot::sync_hotkey(app, screenshot_enabled);
    }

    pub(crate) fn shutdown() {
        screenshot::unregister_hotkey();
    }

    pub(crate) fn note_hub_started(&self, elapsed: Duration, hub_pid: &AtomicU32) {
        self.performance.note_hub_started(elapsed);
        self.sample_hub(hub_pid);
    }

    pub(crate) fn sample_hub(&self, _hub_pid: &AtomicU32) {
        #[cfg(target_os = "macos")]
        self.performance.sample(_hub_pid);
    }

    pub(crate) fn revoke_media_previews(&self) {
        if let Some(proxy) = self.media_previews.get() {
            proxy.revoke_all();
        }
    }
}

#[cfg(test)]
impl Default for AlphaDesktop {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

impl Desktop {
    pub(crate) async fn ensure_local_hub_running(&self) -> Result<Arc<Active>> {
        let mut inner = self.inner.lock().await;
        let active = inner
            .active
            .clone()
            .filter(|active| active.connection.local)
            .context("This device's hub is no longer selected")?;
        if self.quit.load(Ordering::Acquire) != 0 {
            bail!("The desktop app is shutting down");
        }
        if let Some(owned) = inner.hub.as_mut() {
            if owned.child.try_wait()?.is_none() {
                return Ok(active);
            }
            inner.hub = None;
            self.hub_pid.store(0, Ordering::Release);
        }
        let key = credentials::read(&inner.config.installation_id, &active.connection.id)?
            .context("The local hub access key is missing; restore it before starting this hub")?;
        self.start_local(&mut inner, Zeroizing::new(key.to_string()))
            .await?;
        let owned = inner.hub.as_ref().context("Missing owned local hub")?;
        let mut connection = owned.connection.clone();
        connection.server_id = Some(
            owned.identity["serverId"]
                .as_str()
                .context("Missing hub identity")?
                .into(),
        );
        let active = Arc::new(Active {
            http: hub::http(&connection)?,
            connection,
            key,
        });
        self.alpha.revoke_media_previews();
        inner.active = Some(active.clone());
        Ok(active)
    }
}

pub(crate) const MENU_SCREENSHOT: &str = "screenshot";

pub(crate) fn tray_screenshot_label() -> String {
    let translated = i18n::text("trayScreenshot");
    if translated == "trayScreenshot" {
        "Take Screenshot".into()
    } else {
        translated
    }
}

pub(crate) fn screenshot_menu_item(
    app: &tauri::App,
) -> tauri::Result<tauri::menu::MenuItem<tauri::Wry>> {
    tauri::menu::MenuItem::with_id(
        app,
        MENU_SCREENSHOT,
        tray_screenshot_label(),
        cfg!(target_os = "macos"),
        None::<&str>,
    )
}

pub(crate) fn capture_tray_screenshot(app: &tauri::AppHandle) {
    tauri::async_runtime::spawn(screenshot::trigger_configured_capture(app.clone()));
}

/// Opens the official app through macOS Launch Services, without attaching to it.
#[tauri::command]
pub(crate) async fn desktop_open_official_wechat(state: State<'_, Desktop>) -> Result<(), String> {
    if !state
        .inner
        .lock()
        .await
        .active
        .as_ref()
        .is_some_and(|active| active.connection.local)
    {
        return Err("WeChat preparation is only available on this device's hub".into());
    }

    #[cfg(target_os = "macos")]
    {
        let status = tokio::process::Command::new("/usr/bin/open")
            .args(["-b", "com.tencent.xinWeChat"])
            .status()
            .await
            .map_err(|_| "Could not open WeChat")?;
        if status.success() {
            Ok(())
        } else {
            Err("Could not open WeChat".into())
        }
    }
    #[cfg(not(target_os = "macos"))]
    Err("Opening WeChat is only supported on macOS".into())
}

#[derive(serde::Serialize)]
pub(crate) struct PreviewLease {
    ticket: String,
    url: String,
}

#[tauri::command]
pub(crate) async fn desktop_media_preview_open(
    window: tauri::WebviewWindow,
    state: State<'_, Desktop>,
    connection_id: String,
    account_id: String,
    asset_id: String,
    content_type: String,
    byte_length: u64,
    sha256: String,
) -> Result<Option<PreviewLease>, String> {
    if !cfg!(target_os = "macos") || window.label() != "main" {
        return Ok(None);
    }
    Ok(open_media_preview(
        &state,
        connection_id,
        account_id,
        asset_id,
        content_type,
        byte_length,
        sha256,
    )
    .await)
}

async fn open_media_preview(
    state: &Desktop,
    connection_id: String,
    account_id: String,
    asset_id: String,
    content_type: String,
    byte_length: u64,
    sha256: String,
) -> Option<PreviewLease> {
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let active = state
        .inner
        .lock()
        .await
        .active
        .as_ref()
        .filter(|a| a.connection.id == connection_id && a.connection.local)
        .cloned()?;
    let target = preview_http::Target {
        client: active.http.clone(),
        key: active.key.clone(),
        url: preview_http::Target::path(
            crate::config::endpoint(&active.connection.endpoint).ok()?,
            &account_id,
            &asset_id,
        )?,
        content_type,
        length: byte_length,
        etag: format!("\"{sha256}\""),
    };
    // Opening a chat can request many images; keep simultaneous native
    // integrity probes bounded rather than flooding the Hub's readers.
    static PROBES: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    let permit = tokio::time::timeout(std::time::Duration::from_secs(2), PROBES.acquire())
        .await
        .ok()?
        .ok()?;
    let verified = target.probe().await;
    drop(permit);
    if !verified {
        return None;
    }
    let server = state
        .alpha
        .media_previews
        .get_or_try_init(preview_http::Proxy::start)
        .await
        .ok()?;
    let inner = state.inner.lock().await;
    if !inner
        .active
        .as_ref()
        .is_some_and(|now| Arc::ptr_eq(now, &active))
        || state.quit.load(std::sync::atomic::Ordering::Acquire) != 0
    {
        return None;
    }
    let (ticket, url) = server.issue(target)?;
    Some(PreviewLease {
        ticket: ticket.to_string(),
        url,
    })
}

#[tauri::command]
pub(crate) fn desktop_media_preview_close(state: State<'_, Desktop>, ticket: String) {
    if let (Some(server), Ok(id)) = (
        state.alpha.media_previews.get(),
        uuid::Uuid::parse_str(&ticket),
    ) {
        server.revoke(id);
    }
}

#[tauri::command]
pub(crate) async fn desktop_screenshot_settings(
    app: tauri::AppHandle,
    state: State<'_, Desktop>,
    settings: screenshot::ScreenshotSettings,
) -> Result<(), String> {
    let mut inner = state.inner.lock().await;
    let mut next = inner.config.clone();
    next.screenshot_shortcut_enabled = settings.enabled;
    next.screenshot_mode = settings.mode;
    next.screenshot_clipboard_only = settings.clipboard_only;
    next.validate().map_err(|error| error.to_string())?;
    next.save(&state.config_file)
        .map_err(|error| error.to_string())?;
    inner.config = next;
    screenshot::sync_hotkey(&app, settings.enabled);
    Ok(())
}
#[tauri::command]
pub(crate) async fn desktop_capture_screenshot(
    app: tauri::AppHandle,
    state: State<'_, Desktop>,
    mode: Option<String>,
    clipboard_only: Option<bool>,
) -> Result<screenshot::ScreenshotResult, String> {
    let (mode, clipboard_only) = {
        let inner = state.inner.lock().await;
        (
            mode.unwrap_or_else(|| inner.config.screenshot_mode.clone()),
            clipboard_only.unwrap_or(inner.config.screenshot_clipboard_only),
        )
    };
    screenshot::capture_with_settings(&app, &state.alpha.screenshot, &mode, clipboard_only)
        .await
        .map_err(|error| error.to_string())
}
