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
};

/**
 * Makes the page look like the desktop app before it loads. `bootstrapError`, when
 * set, is how opening the selected hub fails; `settings` answers `desktop_settings`.
 * A synthetic `localSession` can provide an account list without forwarding desktop calls.
 */
export async function desktopBridge(page, { bootstrapError = null, settings, localSession = null }) {
  await page.addInitScript(
    ({ bootstrapError, settings, localSession }) => {
      let callbacks = 0;
      let openAttempts = 0;
      const captured = new Set();
      const handlers = new Map();
      const requests = [];
      if (localSession) { window.sceneDesktopRequests = requests; window.sceneDesktopActions = []; }
      globalThis.isTauri = true;
      window.__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        transformCallback: (handler) => {
          handlers.set(++callbacks, handler);
          return callbacks;
        },
        unregisterCallback: (id) => handlers.delete(id),
        convertFileSrc: (path) => path,
        invoke: async (command, args) => {
          if (localSession && ["desktop_capture_wechat_keys", "desktop_wechat_profile_readiness"].includes(command))
            window.sceneDesktopActions.push({ command, dataDir: args.dataDir });
          if (command === "desktop_bootstrap") {
            if (bootstrapError) throw bootstrapError;
            if (!localSession) return null;
            return { id: "local", endpoint: location.origin, local: true, status: localSession.status };
          }
          if (command === "desktop_settings") return settings;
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
    { bootstrapError, settings, localSession },
  );
}
