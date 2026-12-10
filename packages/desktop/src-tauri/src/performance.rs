//! Read-only resource accounting for this desktop instance and its private files.
use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct Startup {
    ready_ms: Option<u64>,
    hub_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct IoBytes {
    read_bytes: u64,
    written_bytes: u64,
}

impl IoBytes {
    fn add(self, other: Self) -> Self {
        Self {
            read_bytes: self.read_bytes.saturating_add(other.read_bytes),
            written_bytes: self.written_bytes.saturating_add(other.written_bytes),
        }
    }
    #[cfg(any(target_os = "macos", test))]
    fn merge(self, other: Self) -> Self {
        Self {
            read_bytes: self.read_bytes.max(other.read_bytes),
            written_bytes: self.written_bytes.max(other.written_bytes),
        }
    }
}

#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IoSample {
    pid: u32,
    birth: u64,
    bytes: IoBytes,
}

#[derive(Default)]
struct ProcessIo {
    by_process: std::collections::BTreeMap<(u32, u64), IoBytes>,
}

impl ProcessIo {
    #[cfg(any(target_os = "macos", test))]
    fn observe(&mut self, sample: IoSample) {
        let entry = self
            .by_process
            .entry((sample.pid, sample.birth))
            .or_default();
        *entry = entry.merge(sample.bytes);
    }

    fn total(&self) -> Option<IoBytes> {
        self.by_process.values().copied().reduce(IoBytes::add)
    }
}

#[derive(Default)]
struct DiskCounters {
    desktop: ProcessIo,
    hub: ProcessIo,
    webkit: ProcessIo,
    hub_online: bool,
    webkit_online: bool,
    #[cfg(target_os = "macos")]
    webkit_pids: Vec<macos::NetworkProcess>,
}

impl DiskCounters {
    fn snapshot(&self) -> DiskIo {
        let desktop = self.desktop.total();
        let hub = self
            .hub
            .total()
            .or_else(|| (!self.hub_online).then(IoBytes::default));
        let webkit = self.webkit.total();
        DiskIo {
            desktop,
            hub,
            webkit,
            total: desktop
                .zip(hub)
                .map(|(d, h)| d.add(h).add(webkit.unwrap_or_default())),
            webkit_online: self.webkit_online,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskIo {
    desktop: Option<IoBytes>,
    hub: Option<IoBytes>,
    webkit: Option<IoBytes>,
    total: Option<IoBytes>,
    webkit_online: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeSnapshot {
    startup: Startup,
    disk_io: DiskIo,
}

pub(crate) struct PerformanceRuntime {
    since: Instant,
    startup: Mutex<Startup>,
    counters: Mutex<DiskCounters>,
}

impl PerformanceRuntime {
    pub(crate) fn new(since: Instant) -> Self {
        Self {
            since,
            startup: Mutex::default(),
            counters: Mutex::default(),
        }
    }

    fn millis(elapsed: Duration) -> u64 {
        elapsed.as_millis().min(u64::MAX as u128) as u64
    }

    fn note_ready(&self) {
        let mut startup = self
            .startup
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        startup
            .ready_ms
            .get_or_insert_with(|| Self::millis(self.since.elapsed()));
    }

    pub(crate) fn note_hub_started(&self, elapsed: Duration) {
        let mut startup = self
            .startup
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if startup.ready_ms.is_none() {
            startup.hub_ms.get_or_insert_with(|| Self::millis(elapsed));
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn sample(&self, hub_pid: &std::sync::atomic::AtomicU32) {
        let mut counters = self
            .counters
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let hub_pid = hub_pid.load(std::sync::atomic::Ordering::Acquire);
        if let Some(desktop) = macos::disk_io(std::process::id()) {
            counters.desktop.observe(desktop);
        }
        counters.hub_online = hub_pid != 0;
        if let Some(hub) = macos::owned_hub_io(hub_pid) {
            counters.hub.observe(hub);
        }
        let samples = macos::owned_webkit_io(&counters.webkit_pids);
        counters.webkit_online = !samples.is_empty();
        for sample in samples {
            counters.webkit.observe(sample);
        }
    }

    fn snapshot(&self) -> RuntimeSnapshot {
        RuntimeSnapshot {
            startup: self
                .startup
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clone(),
            disk_io: self
                .counters
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .snapshot(),
        }
    }
}

#[cfg(test)]
impl Default for PerformanceRuntime {
    fn default() -> Self {
        Self::new(Instant::now())
    }
}

// Keep collecting the process counters even when the performance UI is closed.
#[cfg(target_os = "macos")]
pub(crate) fn start_sampling(app: tauri::AppHandle) {
    use std::sync::atomic::Ordering;
    use tauri::Manager;
    tauri::async_runtime::spawn(async move {
        let mut timer = tokio::time::interval(Duration::from_millis(2000));
        timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut ticks: u32 = 0;
        loop {
            timer.tick().await;
            let discovery = if ticks.is_multiple_of(5) {
                Some(macos::discover_webkit_networking().await)
            } else {
                None
            };
            ticks = ticks.wrapping_add(1);
            let desktop = app.state::<crate::Desktop>();
            if desktop.quit.load(Ordering::Acquire) != 0 {
                break;
            }
            if let Some(pids) = discovery {
                desktop
                    .alpha
                    .performance
                    .counters
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .webkit_pids = pids;
            }
            desktop.alpha.performance.sample(&desktop.hub_pid);
        }
    });
}

#[tauri::command]
pub(crate) fn desktop_performance_mark_ready(state: tauri::State<'_, crate::Desktop>) {
    state.alpha.performance.note_ready();
}

#[tauri::command]
pub(crate) fn desktop_performance_runtime(
    state: tauri::State<'_, crate::Desktop>,
) -> RuntimeSnapshot {
    state.alpha.performance.snapshot()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProcessRow {
    pid: u32,
    parent_pid: u32,
    name: String,
    role: &'static str,
    cpu_percent: f64,
    resident_bytes: u64,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct DiskUsage {
    logical_bytes: u64,
    allocated_bytes: u64,
    files: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StorageSnapshot {
    categories: std::collections::BTreeMap<&'static str, DiskUsage>,
    partial: bool,
    skipped_entries: usize,
}

#[tauri::command]
pub async fn desktop_performance_processes(
    state: tauri::State<'_, crate::Desktop>,
) -> Result<Option<Vec<ProcessRow>>, String> {
    #[cfg(target_os = "macos")]
    {
        use std::sync::atomic::Ordering;
        let hub = state.hub_pid.load(Ordering::Acquire);
        let binaries = state.binaries.clone();
        return tauri::async_runtime::spawn_blocking(move || macos::processes(hub, &binaries))
            .await
            .map_err(|_| "sample_unavailable".to_string())?
            .map(Some);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = state;
        Ok(None)
    }
}

#[tauri::command]
pub async fn desktop_performance_storage(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::Desktop>,
) -> Result<Option<StorageSnapshot>, String> {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        static SCANS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
        let permit = SCANS
            .try_acquire()
            .map_err(|_| "scan_in_progress".to_string())?;
        let paths = app.path();
        let mut roots = vec![
            (state.data.clone(), "hub"),
            (
                paths
                    .app_config_dir()
                    .map_err(|_| "scan_unavailable".to_string())?,
                "config",
            ),
            (
                paths
                    .app_local_data_dir()
                    .map_err(|_| "scan_unavailable".to_string())?,
                "data",
            ),
            (
                paths
                    .app_cache_dir()
                    .map_err(|_| "scan_unavailable".to_string())?,
                "cache",
            ),
            (
                paths
                    .app_log_dir()
                    .map_err(|_| "scan_unavailable".to_string())?,
                "logs",
            ),
        ];
        let id = std::path::Path::new(&app.config().identifier);
        let mut components = id.components();
        if matches!(
            (components.next(), components.next()),
            (Some(std::path::Component::Normal(_)), None)
        ) {
            if let Ok(home) = paths.home_dir() {
                roots.push((home.join("Library/WebKit").join(id), "webview"));
            }
        }
        let exe = std::env::current_exe().map_err(|_| "scan_unavailable".to_string())?;
        let bundle = state.binaries.parent().and_then(|contents| {
            contents
                .file_name()
                .filter(|name| *name == "Contents")
                .and_then(|_| contents.parent())
                .filter(|root| root.extension().is_some_and(|ext| ext == "app"))
        });
        if let Some(bundle) = bundle {
            roots.push((bundle.to_owned(), "app"));
        } else {
            // Do not count the checkout, development build directory or sibling projects.
            roots.push((exe, "app"));
            for binary in ["wx", "ffmpeg", "ffprobe"] {
                roots.push((state.binaries.join(binary), "app"));
            }
        }

        return tauri::async_runtime::spawn_blocking(move || {
            let _permit = permit;
            macos::storage(roots)
        })
        .await
        .map(Some)
        .map_err(|_| "scan_unavailable".to_string());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, state);
        Ok(None)
    }
}

#[cfg(test)]
mod runtime_tests {
    use super::*;

    #[test]
    fn startup_records_the_first_ready_screen_and_only_the_startup_hub() {
        let runtime = PerformanceRuntime::new(Instant::now() - Duration::from_secs(1));
        runtime.note_hub_started(Duration::from_millis(350));
        runtime.note_ready();
        let first = runtime.snapshot().startup;
        assert!(first.ready_ms.unwrap() >= 1000);
        assert_eq!(first.hub_ms, Some(350));
        runtime.note_hub_started(Duration::from_secs(9));
        runtime.note_ready();
        let later = runtime.snapshot().startup;
        assert_eq!(later.ready_ms, first.ready_ms);
        assert_eq!(later.hub_ms, first.hub_ms);
    }

    #[test]
    fn disk_totals_include_webkit_and_survive_pid_reuse_without_double_counting() {
        let sample = |pid, birth, read, write| IoSample {
            pid,
            birth,
            bytes: IoBytes {
                read_bytes: read,
                written_bytes: write,
            },
        };
        let mut stats = DiskCounters::default();
        stats.desktop.observe(sample(1, 1, 10, 100));
        stats.hub.observe(sample(9, 2, 20, 200));
        assert_eq!(stats.snapshot().total.unwrap().written_bytes, 300);
        assert!(stats.snapshot().webkit.is_none());
        stats.webkit.observe(sample(12, 3, 30, 300));
        stats.webkit.observe(sample(12, 3, 29, 299));
        stats.webkit.observe(sample(12, 4, 1, 3));
        let io = stats.snapshot();
        assert_eq!(
            io.webkit.unwrap(),
            IoBytes {
                read_bytes: 31,
                written_bytes: 303
            }
        );
        assert_eq!(
            io.total.unwrap(),
            IoBytes {
                read_bytes: 61,
                written_bytes: 603
            }
        );
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::*;
    use std::{
        collections::{BTreeMap, HashMap, HashSet},
        ffi::OsStr,
        fs::{self, Metadata},
        io,
        os::unix::fs::MetadataExt,
        path::{Path, PathBuf},
        time::{Duration, Instant},
    };

    pub(super) fn disk_io(pid: u32) -> Option<IoSample> {
        let signed = i32::try_from(pid).ok().filter(|&value| value > 0)?;
        let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
        // RUSAGE_INFO_V2 tells libproc the buffer's exact structure and size.
        if unsafe { libc::proc_pid_rusage(signed, libc::RUSAGE_INFO_V2, usage.as_mut_ptr().cast()) }
            != 0
        {
            return None;
        }
        let usage = unsafe { usage.assume_init() };
        Some(IoSample {
            pid,
            birth: usage.ri_proc_start_abstime,
            bytes: IoBytes {
                read_bytes: usage.ri_diskio_bytesread,
                written_bytes: usage.ri_diskio_byteswritten,
            },
        })
    }

    fn bsd_info(pid: u32) -> Option<libc::proc_bsdinfo> {
        let signed = i32::try_from(pid).ok().filter(|&value| value > 0)?;
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        let n = unsafe {
            libc::proc_pidinfo(
                signed,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if n != size {
            return None;
        }
        let info = unsafe { info.assume_init() };
        (info.pbi_pid == pid && info.pbi_uid == unsafe { libc::geteuid() }).then_some(info)
    }

    fn birth(info: &libc::proc_bsdinfo) -> (u64, u64) {
        (info.pbi_start_tvsec, info.pbi_start_tvusec)
    }

    pub(super) fn owned_hub_io(pid: u32) -> Option<IoSample> {
        let info = bsd_info(pid)?;
        if info.pbi_ppid != std::process::id() {
            return None;
        }
        let usage = disk_io(pid)?;
        (birth(&bsd_info(pid)?) == birth(&info)).then_some(usage)
    }

    // Darwin's proc_pidcoalitioninfo from bsd/sys/proc_info.h. If the
    // selector/layout is unavailable, attribution fails closed.
    fn coalition(pid: u32) -> Option<[u64; 2]> {
        const PROC_PIDCOALITIONINFO: i32 = 20;
        #[repr(C)]
        struct CoalitionInfo {
            ids: [u64; 2],
            reserved: [u64; 3],
        }
        let pid = i32::try_from(pid).ok().filter(|&p| p > 0)?;
        let mut data = CoalitionInfo {
            ids: [0; 2],
            reserved: [0; 3],
        };
        let size = std::mem::size_of_val(&data) as i32;
        let read = unsafe {
            libc::proc_pidinfo(
                pid,
                PROC_PIDCOALITIONINFO,
                0,
                (&mut data as *mut CoalitionInfo).cast(),
                size,
            )
        };
        (read == size && data.ids.iter().all(|id| *id != 0)).then_some(data.ids)
    }

    fn is_system_networking(pid: u32) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let Ok(pid) = i32::try_from(pid) else {
            return false;
        };
        let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let n = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), buffer.len() as u32) };
        if n <= 0 {
            return false;
        }
        let raw = &buffer[..buffer.iter().position(|x| *x == 0).unwrap_or(buffer.len())];
        let path = Path::new(OsStr::from_bytes(raw));
        let system = path.starts_with("/System/Library")
            || path.starts_with("/System/Volumes/Preboot/Cryptexes/OS/System/Library");
        system
            && path
                .components()
                .any(|part| part.as_os_str() == "WebKit.framework")
            && path.ends_with(
                "com.apple.WebKit.Networking.xpc/Contents/MacOS/com.apple.WebKit.Networking",
            )
    }

    fn registered_networking_pids(text: &str, owner: u32) -> Vec<u32> {
        let mut entries = Vec::new();
        let mut name = None;
        for line in text.lines() {
            let line = line.trim_start();
            if let Some((index, remainder)) = line.split_once(") \"") {
                if !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit()) {
                    name = remainder.rsplit_once("\" ASN:").map(|(label, _)| label);
                }
            }
            if let Some(pid) = line
                .strip_prefix("pid = ")
                .and_then(|text| text.split_whitespace().next())
                .and_then(|pid| pid.parse::<u32>().ok())
            {
                if let Some(label) = name.take() {
                    entries.push((label, pid));
                }
            }
        }
        let Some((label, _)) = entries.iter().find(|(_, pid)| *pid == owner) else {
            return Vec::new();
        };
        // A bare display name is not an identity, particularly for debug apps
        // sharing their launcher's coalition. Reject ambiguous registrations.
        if entries
            .iter()
            .filter(|(other, _)| other.eq_ignore_ascii_case(label))
            .count()
            != 1
        {
            return Vec::new();
        }
        let network = format!("{label} Networking");
        entries
            .into_iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case(&network))
            .map(|(_, pid)| pid)
            .collect()
    }

    pub(super) struct NetworkProcess {
        pid: u32,
        birth: (u64, u64),
    }

    fn verify_network_process(pid: u32, owner: [u64; 2]) -> Option<NetworkProcess> {
        let before = bsd_info(pid)?;
        if coalition(pid) != Some(owner) || !is_system_networking(pid) {
            return None;
        }
        let born = birth(&before);
        (birth(&bsd_info(pid)?) == born).then_some(NetworkProcess { pid, birth: born })
    }

    pub(super) async fn discover_webkit_networking() -> Vec<NetworkProcess> {
        let mut command = tokio::process::Command::new("/usr/bin/lsappinfo");
        command
            .arg("list")
            .kill_on_drop(true)
            .stderr(std::process::Stdio::null());
        let candidates = match tokio::time::timeout(Duration::from_secs(2), command.output()).await
        {
            Ok(Ok(output)) if output.status.success() => registered_networking_pids(
                &String::from_utf8_lossy(&output.stdout),
                std::process::id(),
            ),
            _ => Vec::new(),
        };
        let Some(owner) = coalition(std::process::id()) else {
            return Vec::new();
        };
        candidates
            .into_iter()
            .filter_map(|pid| verify_network_process(pid, owner))
            .collect()
    }

    pub(super) fn owned_webkit_io(processes: &[NetworkProcess]) -> Vec<IoSample> {
        let Some(owner) = coalition(std::process::id()) else {
            return Vec::new();
        };
        processes
            .iter()
            .filter_map(|process| {
                let verified = verify_network_process(process.pid, owner)?;
                if verified.birth != process.birth {
                    return None;
                }
                let sample = disk_io(process.pid)?;
                (birth(&bsd_info(process.pid)?) == process.birth).then_some(sample)
            })
            .collect()
    }

    struct PsRow<'a> {
        pid: u32,
        parent_pid: u32,
        uid: u32,
        cpu: f64,
        rss_kib: u64,
        executable: &'a str,
    }

    fn parse_ps(line: &str) -> Option<PsRow<'_>> {
        let mut rest = line;
        fn field<'a>(rest: &mut &'a str) -> Option<&'a str> {
            let (value, tail) = rest.trim_start().split_once(char::is_whitespace)?;
            *rest = tail;
            Some(value)
        }
        let row = PsRow {
            pid: field(&mut rest)?.parse().ok()?,
            parent_pid: field(&mut rest)?.parse().ok()?,
            uid: field(&mut rest)?.parse().ok()?,
            cpu: field(&mut rest)?.parse().ok()?,
            rss_kib: field(&mut rest)?.parse().ok()?,
            executable: rest.trim(),
        };
        (row.cpu.is_finite() && row.cpu >= 0.0 && !row.executable.is_empty()).then_some(row)
    }

    fn select_processes(
        input: &str,
        desktop: u32,
        hub: u32,
        binaries: &Path,
    ) -> Option<Vec<ProcessRow>> {
        let mut children: HashMap<u32, Vec<PsRow<'_>>> = HashMap::new();
        let (root, rows): (Vec<_>, Vec<_>) = input
            .lines()
            .filter_map(parse_ps)
            .partition(|row| row.pid == desktop);
        let root = root.into_iter().next()?;
        let uid = root.uid;
        for row in rows {
            if row.uid == uid && row.executable != "/bin/ps" {
                children.entry(row.parent_pid).or_default().push(row);
            }
        }
        let mut selected = Vec::new();
        let mut queue = std::collections::VecDeque::from([root]);
        while let Some(row) = queue.pop_front() {
            let path = Path::new(row.executable);
            let name = path
                .file_name()
                .and_then(OsStr::to_str)
                .unwrap_or("process");
            let bundled = path.parent() == Some(binaries);
            let role = match name {
                _ if row.pid == desktop => "desktop",
                "wx" if row.pid == hub && row.parent_pid == desktop => "hub",
                "ffmpeg" | "ffprobe" if bundled => "media",
                "screencapture" if path == Path::new("/usr/sbin/screencapture") => "screenshot",
                _ => "helper",
            };
            selected.push(ProcessRow {
                pid: row.pid,
                parent_pid: row.parent_pid,
                name: name.to_owned(),
                role,
                cpu_percent: row.cpu,
                resident_bytes: row.rss_kib.saturating_mul(1024),
            });
            if let Some(mut rows) = children.remove(&row.pid) {
                rows.sort_unstable_by_key(|child| child.pid);
                queue.extend(rows);
            }
        }
        Some(selected)
    }

    pub(super) fn processes(hub: u32, binaries: &Path) -> Result<Vec<ProcessRow>, String> {
        let output = std::process::Command::new("/bin/ps")
            .args(["-ww", "-axo", "pid=,ppid=,uid=,pcpu=,rss=,comm="])
            .env("LC_ALL", "C")
            .output()
            .map_err(|_| "sample_unavailable".to_string())?;
        if !output.status.success() {
            return Err("sample_unavailable".to_string());
        }
        select_processes(
            &String::from_utf8_lossy(&output.stdout),
            std::process::id(),
            hub,
            binaries,
        )
        .ok_or_else(|| "sample_unavailable".to_string())
    }

    const KINDS: &[&str] = &[
        "app",
        "profileDatabases",
        "historyMirror",
        "hubState",
        "media",
        "cache",
        "webview",
        "logs",
        "backups",
        "config",
        "other",
    ];
    const ENTRY_LIMIT: usize = 250_000;
    const TIME_LIMIT: Duration = Duration::from_secs(4);
    const DEPTH_LIMIT: usize = 64;

    fn kind(root: &str, relative: &Path) -> &'static str {
        let name = relative.file_name().and_then(OsStr::to_str).unwrap_or("");
        let named = |needles: &[&str]| {
            relative.iter().any(|part| {
                needles
                    .iter()
                    .any(|needle| part.eq_ignore_ascii_case(needle))
            })
        };
        match root {
            "app" => "app",
            "cache" => "cache",
            "webview" => "webview",
            "logs" => "logs",
            "hub" => {
                if named(&["backup", "backups", "recovery-backups", "snapshots"]) {
                    "backups"
                } else if named(&["logs", "log"]) || name.ends_with(".log") {
                    "logs"
                } else if named(&["cache", "caches", "wcdb_media_cache"]) {
                    "cache"
                } else if ["", "-wal", "-shm", "-journal"]
                    .iter()
                    .any(|suffix| name.strip_prefix("wcdb_sync.sqlite") == Some(*suffix))
                {
                    "historyMirror"
                } else if named(&["db_storage"]) {
                    "profileDatabases"
                } else if named(&["media", "msg", "attach", "filestorage"]) {
                    "media"
                } else if named(&["network", "wcdb-profiles"])
                    || matches!(
                        name,
                        "desktop-server.toml"
                            | "wcdb_all_keys.json"
                            | "wcdb_image_key.json"
                            | "wcdb_prepared.json"
                    )
                {
                    "config"
                } else if name.contains(".sqlite") || named(&["agent"]) {
                    "hubState"
                } else {
                    "other"
                }
            }
            _ if named(&["WebKit", "CacheStorage", "Caches"]) => "cache",
            _ if named(&["settings"]) || name.ends_with(".json") || name.ends_with(".plist") => {
                "config"
            }
            _ => "other",
        }
    }

    struct Scanner {
        totals: StorageSnapshot,
        seen: HashSet<(u64, u64)>,
        roots: Vec<(PathBuf, &'static str)>,
        visited: usize,
        entry_limit: usize,
        deadline: Instant,
    }

    impl Scanner {
        fn exhausted(&self) -> bool {
            self.visited >= self.entry_limit || Instant::now() >= self.deadline
        }

        fn skipped(&mut self) {
            self.totals.partial = true;
            self.totals.skipped_entries += 1;
        }

        fn visit(&mut self, path: &Path, metadata: Metadata, device: u64, depth: usize) {
            self.visited += 1;
            if metadata.file_type().is_symlink() {
                return;
            }
            if metadata.dev() != device || depth >= DEPTH_LIMIT {
                self.skipped();
                return;
            }
            if metadata.is_dir() {
                let Ok(entries) = fs::read_dir(path) else {
                    self.skipped();
                    return;
                };
                for entry in entries {
                    if self.exhausted() {
                        self.totals.partial = true;
                        break;
                    }
                    let Ok(entry) = entry else {
                        self.skipped();
                        self.visited += 1;
                        continue;
                    };
                    let p = entry.path();
                    // symlink_metadata returns only metadata for the link, not its target.
                    match fs::symlink_metadata(&p) {
                        Ok(meta) => self.visit(&p, meta, device, depth + 1),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {
                            self.visited += 1;
                        }
                        Err(_) => {
                            self.visited += 1;
                            self.skipped();
                        }
                    }
                }
            } else if metadata.is_file() {
                if metadata.nlink() > 1 && !self.seen.insert((metadata.dev(), metadata.ino())) {
                    return;
                }
                let category = self
                    .roots
                    .iter()
                    .find_map(|(root, label)| {
                        let relative = path.strip_prefix(root).ok()?;
                        Some(kind(label, relative))
                    })
                    .unwrap_or("other");
                let value = self.totals.categories.entry(category).or_default();
                value.logical_bytes = value.logical_bytes.saturating_add(metadata.len());
                value.allocated_bytes = value
                    .allocated_bytes
                    .saturating_add(metadata.blocks().saturating_mul(512));
                value.files += 1;
            }
        }
    }

    fn scan(
        mut roots: Vec<(PathBuf, &'static str)>,
        entry_limit: usize,
        limit: Duration,
    ) -> StorageSnapshot {
        // The most specific match determines the category; overlapping roots
        // are only traversed once.
        let mut unique = HashSet::new();
        roots.retain(|(path, _)| unique.insert(path.clone()));
        roots.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
        let mut scanner = Scanner {
            totals: StorageSnapshot {
                categories: KINDS
                    .iter()
                    .map(|kind| (*kind, DiskUsage::default()))
                    .collect::<BTreeMap<_, _>>(),
                partial: false,
                skipped_entries: 0,
            },
            seen: HashSet::new(),
            roots: roots.clone(),
            visited: 0,
            entry_limit,
            deadline: Instant::now() + limit,
        };
        let mut covered: Vec<PathBuf> = Vec::new();
        for (path, _) in roots.into_iter().rev() {
            if covered.iter().any(|prev| path.starts_with(prev)) {
                continue;
            }
            if scanner.exhausted() {
                scanner.totals.partial = true;
                break;
            }
            match fs::symlink_metadata(&path) {
                Ok(meta) => {
                    if meta.is_dir() {
                        covered.push(path.clone());
                    }
                    let device = meta.dev();
                    scanner.visit(&path, meta, device, 0);
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(_) => scanner.skipped(),
            }
        }
        scanner.totals
    }

    pub(super) fn storage(roots: Vec<(PathBuf, &'static str)>) -> StorageSnapshot {
        scan(roots, ENTRY_LIMIT, TIME_LIMIT)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn project_process_tree_uses_parent_uid_and_preserves_executable_spaces() {
            let rows = select_processes(
                "7 1 501 3.1 30 /Test Folder/agent-wechat\n8 7 501 201.5 20 /Test Folder/wx\n9 8 501 0.2 12 /Test Folder/ffmpeg\n10 7 501 0 5 /bin/ps\n11 7 502 0 10 /Test Folder/unrelated\n12 11 501 0 10 /Test Folder/unrelated\n13 1 501 0 10 /Test Folder/wx\n",
                7, 8, Path::new("/Test Folder"),
            ).unwrap();
            assert_eq!(
                rows.iter()
                    .map(|row| (row.pid, row.role))
                    .collect::<Vec<_>>(),
                [(7, "desktop"), (8, "hub"), (9, "media")]
            );
            assert_eq!(rows[1].resident_bytes, 20 * 1024);
            assert_eq!(rows[1].cpu_percent, 201.5);
        }

        #[test]
        fn launch_services_requires_the_exact_registered_owner() {
            let output = concat!(
                "1) \"AgentWechat\" ASN:0x0-0x1:\n pid = 70 token=[...]\n",
                "2) \"AgentWechat Networking\" ASN:0x0-0x2:\n pid = 71 token=[...]\n",
                "3) \"Other Networking\" ASN:0x0-0x3:\n pid = 77 token=[...]\n",
            );
            assert_eq!(registered_networking_pids(output, 70), vec![71]);
            assert!(registered_networking_pids(output, 72).is_empty());
            let ambiguous = format!("{output}4) \"AgentWechat\" ASN:0x0-0x4:\n pid = 73");
            assert!(registered_networking_pids(&ambiguous, 70).is_empty());
            assert!(!is_system_networking(std::process::id()));
        }

        #[test]
        fn macos_reports_the_process_disk_write_counter() {
            let pid = std::process::id();
            let usage = disk_io(pid).expect("own process usage");
            assert_eq!(usage.pid, pid);
            assert_ne!(usage.birth, 0);
            assert!(owned_hub_io(pid).is_none());
        }

        #[test]
        fn macos_ps_reports_this_process() {
            let rows = processes(0, Path::new("/not-a-bundle")).unwrap();
            assert_eq!(rows[0].pid, std::process::id());
            assert_eq!(rows[0].role, "desktop");
            assert!(rows[0].resident_bytes > 0);
        }

        #[test]
        fn storage_assigns_categories_once_and_excludes_link_targets() {
            let temp = tempfile::tempdir().unwrap();
            let root = temp.path().join("appdata");
            let hub = root.join("hub");
            for (relative, size) in [
                ("hub/accounts/fixture/profile/db_storage/message.db", 5usize),
                ("hub/accounts/fixture/agent/wcdb_sync.sqlite-wal", 7),
                ("hub/accounts/fixture/agent/control.sqlite", 11),
                ("hub/accounts/fixture/agent/media/picture", 13),
                ("hub/accounts/fixture/agent/wcdb_media_cache/thumb", 17),
                ("hub/backups/db_storage/message.db", 19),
                ("settings/desktop.json", 23),
                ("WebKit/WebsiteData/fixture.db", 29),
            ] {
                let file = root.join(relative);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                fs::write(file, vec![0; size]).unwrap();
            }
            fs::hard_link(
                hub.join("accounts/fixture/agent/media/picture"),
                hub.join("accounts/fixture/agent/media/same-picture"),
            )
            .unwrap();
            let outside = temp.path().join("not-owned");
            fs::write(&outside, vec![0; 100]).unwrap();
            std::os::unix::fs::symlink(outside, hub.join("external")).unwrap();
            let result = storage(vec![
                (root.clone(), "config"),
                (hub, "hub"),
                (root.clone(), "data"),
                (root.join("WebKit"), "webview"),
            ]);
            assert!(!result.partial);
            for (category, bytes) in [
                ("profileDatabases", 5),
                ("historyMirror", 7),
                ("hubState", 11),
                ("media", 13),
                ("cache", 17),
                ("backups", 19),
                ("config", 23),
                ("webview", 29),
            ] {
                assert_eq!(result.categories[category].logical_bytes, bytes);
                assert_eq!(result.categories[category].files, 1);
            }
            assert_eq!(
                result
                    .categories
                    .values()
                    .map(|value| value.files)
                    .sum::<usize>(),
                8
            );
            assert!(scan(vec![(root, "data")], 1, TIME_LIMIT).partial);
        }
    }
}
