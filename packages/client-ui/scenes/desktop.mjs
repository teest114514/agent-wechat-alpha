// Stands in for the desktop app's native side so scenes can show desktop-only
// screens in a plain browser. The UI detects the desktop app through
// `globalThis.isTauri` and calls native commands through
// `window.__TAURI_INTERNALS__.invoke`; this answers those calls from fixed data.

/**
 * Desktop settings as `desktop_settings` returns them after an earlier run of the
 * app left its hub running on the local port.
 */
export const LEFTOVER_HUB_SETTINGS = {
  connections: [
    { id: "local", name: "This device", endpoint: "http://127.0.0.1:6174", local: true },
    { id: "lab", name: "Lab", endpoint: "https://lab.example:8448", local: false },
  ],
  active: "local",
  localPort: 6174,
  networkPort: 6175,
  networkEnabled: false,
  networkAddresses: [],
  certificate: null,
  cliPath: "/Applications/AgentWechat.app/Contents/MacOS/wx",
  notificationsEnabled: true,
  notificationSoundEnabled: true,
  notificationStatus: "Connect to a hub to receive notifications",
  keepLocalHubRunning: false,
  localHubError: "An earlier AgentWechat session left its hub running on port 6174",
  leftoverHub: true,
  localHubStatus: {
    state: "failed",
    reason: "An earlier AgentWechat session left its hub running on port 6174",
    leftover: true,
    portInUseByOther: false,
  },
};

export const CRASHED_HUB_SETTINGS = {
  ...LEFTOVER_HUB_SETTINGS,
  localHubError:
    "The local hub exited unexpectedly (signal 9). Existing profiles were preserved.",
  leftoverHub: false,
  localHubStatus: {
    state: "crashed",
    reason:
      "The local hub exited unexpectedly (signal 9). Existing profiles were preserved.",
    leftover: false,
    portInUseByOther: false,
  },
};

export const OFFICIAL_CONFLICT_HUB_SETTINGS = {
  ...LEFTOVER_HUB_SETTINGS,
  localHubError:
    "Official WeChat is running on this device. Quit official WeChat before starting this device's hub so only one app writes to your profile.",
  leftoverHub: false,
  localHubStatus: {
    state: "official_conflict",
    reason:
      "Official WeChat is running on this device. Quit official WeChat before starting this device's hub so only one app writes to your profile.",
    leftover: false,
    portInUseByOther: false,
  },
};

export const STOPPED_HUB_SETTINGS = {
  ...LEFTOVER_HUB_SETTINGS,
  localHubError: null,
  leftoverHub: false,
  localHubStatus: {
    state: "stopped",
    reason:
      "This device's hub was stopped and will not restart automatically.",
    leftover: false,
    portInUseByOther: false,
  },
};

export const DESKTOP_PERFORMANCE = {
  runtime: {
    startup: { readyMs: 6340, hubMs: 2150 },
    diskIo: {
      desktop: { readBytes: 1 * 1024 * 1024, writtenBytes: 32 * 1024 * 1024 },
      hub: { readBytes: 2 * 1024 * 1024, writtenBytes: 128 * 1024 * 1024 },
      webkit: { readBytes: 4 * 1024 * 1024, writtenBytes: 256 * 1024 * 1024 },
      total: { readBytes: 7 * 1024 * 1024, writtenBytes: 416 * 1024 * 1024 },
      webkitOnline: true,
    },
  },
  processes: [
    { pid: 120, parentPid: 1, name: "agent-wechat", role: "desktop", cpuPercent: 6.4, residentBytes: 100 * 1024 * 1024 },
    { pid: 121, parentPid: 120, name: "wx", role: "hub", cpuPercent: 14.6, residentBytes: 242 * 1024 * 1024 },
    { pid: 128, parentPid: 121, name: "ffmpeg", role: "media", cpuPercent: 19.2, residentBytes: 18 * 1024 * 1024 },
  ],
  storage: {
    categories: {
      app: { allocatedBytes: 120 * 1024 * 1024, logicalBytes: 120 * 1024 * 1024, files: 51 },
      profileDatabases: { allocatedBytes: 900 * 1024 * 1024, logicalBytes: 915 * 1024 * 1024, files: 22 },
      historyMirror: { allocatedBytes: 96 * 1024 * 1024, logicalBytes: 96 * 1024 * 1024, files: 3 },
      media: { allocatedBytes: 1150 * 1024 * 1024, logicalBytes: 1147 * 1024 * 1024, files: 4500 },
      cache: { allocatedBytes: 30 * 1024 * 1024, logicalBytes: 28 * 1024 * 1024, files: 423 },
    },
    partial: false,
    skippedEntries: 0,
  },
};

/**
 * Makes the page look like the desktop app before it loads. `bootstrapError`, when
 * set, is how opening the selected hub fails; `settings` answers `desktop_settings`.
 * A synthetic `localSession` can provide an account list without forwarding desktop calls.
 */
export async function desktopBridge(page, { bootstrapError = null, settings, localSession = null, performance = null }) {
  await page.addInitScript(
    ({ bootstrapError, settings, localSession, performance }) => {
      let callbacks = 0;
      let openAttempts = 0;
      let startupReady = false;
      const captured = new Set();
      const handlers = new Map();
      const listeners = new Map();
      const requests = [];
      let currentSettings = settings;
      function setHubStatus(state, reason = null) {
        const payload = { state, reason, leftover: false, portInUseByOther: false };
        currentSettings = { ...currentSettings, localHubStatus: payload, localHubError: null, leftoverHub: false };
        for (const [id, event] of listeners) {
          if (event === "desktop-hub-status") handlers.get(id)?.({ event, id, payload });
        }
      }
      if (localSession) { window.sceneDesktopRequests = requests; window.sceneDesktopActions = []; }
      globalThis.isTauri = true;
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
        unregisterListener: (_event, id) => {
          listeners.delete(id);
          handlers.delete(id);
        },
      };
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        transformCallback: (handler) => {
          handlers.set(++callbacks, handler);
          return callbacks;
        },
        unregisterCallback: (id) => handlers.delete(id),
        convertFileSrc: (path) => path,
        invoke: async (command, args) => {
          if (command === "plugin:event|listen") {
            listeners.set(args.handler, args.event);
            return args.handler;
          }
          if (command === "plugin:event|unlisten") return null;
          if (localSession && ["desktop_capture_wechat_keys", "desktop_wechat_profile_readiness"].includes(command))
            window.sceneDesktopActions.push({ command, dataDir: args.dataDir });
          if (command === "desktop_bootstrap") {
            if (bootstrapError) throw bootstrapError;
            if (!localSession) return null;
            return { id: "local", endpoint: location.origin, local: true, status: localSession.status };
          }
          if (command === "desktop_settings") return currentSettings;
          if (command === "desktop_restart_local") {
            setHubStatus("running");
            return null;
          }
          if (command === "desktop_stop_local") {
            setHubStatus("stopped", "This device's hub was stopped and will not restart automatically.");
            return null;
          }
          if (command === "desktop_cancel_local_start") {
            if (currentSettings?.localHubStatus?.state === "starting")
              setHubStatus("stopped", "Local hub startup was cancelled. Start it again when you are ready.");
            return null;
          }
          if (command === "desktop_performance_mark_ready") {
            startupReady = true;
            return null;
          }
          if (command === "desktop_performance_runtime") return performance && {
            ...performance.runtime,
            startup: { ...performance.runtime.startup, readyMs: startupReady ? performance.runtime.startup.readyMs : null },
          };
          if (command === "desktop_performance_processes") return performance?.processes ?? null;
          if (command === "desktop_performance_storage") return performance?.storage ?? null;
          if (command === "desktop_wechat_profiles" && localSession) {
            const base = "/Users/fixture/Library/Containers/com.tencent.xinWeChat/Data/Documents/xwechat_files/";
            return ["wxid_fixture_0001", "wxid_ready_0002", "wxid_error_0003"].map(name => base + name);
          }
          if (command === "desktop_wechat_profile_readiness" && localSession) {
            if (args.dataDir.endsWith("wxid_error_0003")) throw new Error("Synthetic check failure");
            const ready = args.dataDir.endsWith("wxid_ready_0002") || captured.has(args.dataDir);
            return { dataDir: args.dataDir, state: ready ? "ready" : "missing",
              verified: ready ? 5 : 0, total: 5, imagePresent: ready, imageVerified: ready,
              wechatRunning: false, failures: {} };
          }
          if (command === "desktop_capture_wechat_keys" && localSession) {
            if (++openAttempts === 1) {
              args.events.onmessage({ stage: "quit_failed", verified: 0, total: 22, image: false, candidateCount: 3, saltMatches: 2, failures: { invalidKey: 2, noCandidate: 20 } });
              throw new Error("Synthetic capture failure");
            }
            captured.add(args.dataDir);
            const result = { stage: "complete", verified: 5, total: 5, image: true, candidateCount: 3, saltMatches: 5, failures: {} };
            args.events.onmessage(result);
            return result;
          }
          if (command === "desktop_open_official_wechat" && localSession) {
            if (++openAttempts === 1) throw new Error("Synthetic launch failure");
            return null;
          }
          if (command === "http_request" && localSession) {
            const { path, method } = args.request;
            requests.push([method, path]);
            // Connected desktop scenes share the isolated simulator. Only test
            // GETs are forwarded; the login-only fixtures below are unchanged.
            if (localSession.proxy && method === "GET") {
              if (path.includes("/events/stream"))
                return { status: 200, headers: { "content-type": "text/event-stream" } };
              if (!path.startsWith("/v1/")) throw new Error("Unexpected fixture URL");
              const { token } = await (await fetch("/__dev/session")).json();
              const response = await fetch(path, { headers: { Authorization: `Bearer ${token}` } });
              const handler = handlers.get(args.channel.id);
              const raw = new Uint8Array(await response.arrayBuffer());
              let bytes = "";
              for (let start = 0; start < raw.length; start += 4096)
                bytes += String.fromCharCode(...raw.subarray(start, start + 4096));
              handler({ index: 0, message: { type: "data", bytes: btoa(bytes) } });
              handler({ index: 1, message: { type: "end" } });
              handler({ index: 2, end: true });
              return { status: response.status, headers: Object.fromEntries(response.headers) };
            }
            const isList = method === "GET" && path.split("?")[0] === "/v1/accounts";
            const body = isList ? { items: localSession.accounts } : { code: "scene_not_implemented" };
            const handler = handlers.get(args.channel.id);
            handler({ index: 0, message: { type: "data", bytes: btoa(JSON.stringify(body)) } });
            handler({ index: 1, message: { type: "end" } });
            handler({ index: 2, end: true });
            return { status: isList ? 200 : 404, headers: { "content-type": "application/json" } };
          }
          if (command === "plugin:autostart|is_enabled") return false;
          return null;
        },
      };
    },
    { bootstrapError, settings, localSession, performance },
  );
}
