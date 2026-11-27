import type { WcdbKeyReadiness } from "@agent-wechat/shared";

export type AccountKeyReadiness = {
  state: "ready" | "partial" | "missing";
  verified: number;
  total: number;
  imagePresent: boolean;
  imageVerified: boolean;
  imageTemplateAvailable?: boolean;
};

export function summarizeAccountKeys(value: WcdbKeyReadiness): AccountKeyReadiness {
  const db = value.databaseKey;
  const image = value.imageKey;
  const databaseReady = db.present && db.verifiedDatabases > 0 &&
    (db.totalDatabases === 0 || db.verifiedDatabases === db.totalDatabases);
  return {
    state: databaseReady && image.present && image.verified ? "ready" :
      db.present || image.present ? "partial" : "missing",
    verified: db.verifiedDatabases,
    total: db.totalDatabases,
    imagePresent: image.present,
    imageVerified: image.present && image.verified,
    imageTemplateAvailable: image.templateAvailable,
  };
}

/** Match only the account itself or its official four-hex-character folder suffix. */
export function matchesAccountProfile(username: string, dir: string): boolean {
  const own = username.trim();
  const name = dir.split("/").filter(Boolean).pop() ?? "";
  if (!own) return false;
  if (name === own) return true;
  const suffix = name.startsWith(own + "_") ? name.slice(own.length + 1) : "";
  return /^[0-9a-f]{4}$/i.test(suffix);
}

/** Pick a complete snapshot; never combine keys from different source profiles. */
export async function readAccountKeyReadiness(
  readConfigured: () => Promise<WcdbKeyReadiness>,
  readPrepared?: () => Promise<AccountKeyReadiness | null>,
): Promise<AccountKeyReadiness> {
  let configured: WcdbKeyReadiness | null = null;
  try { configured = await readConfigured(); } catch { /* Try the same account's prepared files. */ }
  const base = configured ? summarizeAccountKeys(configured) : null;
  if (base?.state === "ready") return base;
  let local: AccountKeyReadiness | null = null;
  let localFailed = false;
  try { local = await readPrepared?.() ?? null; } catch { localFailed = true; }
  if (local?.state === "ready") return local;
  if (base && base.state !== "missing") return base;
  if (local) return local;
  // If the account has no configured source, a failed local check leaves the
  // preparation status unknown, not "missing".
  if (base && (!localFailed || configured?.dataDir)) return base;
  throw new Error("key_readiness_unavailable");
}

/** Recheck pending image keys only while visible, serially, until a sample verifies. */
export function watchPendingImageKey(options: {
  read: () => Promise<AccountKeyReadiness>;
  onValue: (value: AccountKeyReadiness) => void;
  onError: (retrying: boolean) => void;
  onChecking: (checking: boolean) => void;
  isVisible: () => boolean;
  schedule?: (task: () => void, delay: number) => ReturnType<typeof setTimeout>;
  clear?: (timer: ReturnType<typeof setTimeout>) => void;
}) {
  const schedule = options.schedule ?? setTimeout;
  const clear = options.clear ?? clearTimeout;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false, reading = false, pending = false, started = false;
  function pause() {
    if (timer !== undefined) clear(timer);
    timer = undefined;
  }
  async function refresh() {
    pause();
    if (stopped || reading || !options.isVisible()) return;
    reading = true;
    if (!started) options.onChecking(true);
    started = true;
    let delay = 10_000;
    try {
      const value = await options.read();
      if (stopped) return;
      pending = value.imagePresent && !value.imageVerified;
      options.onValue(value);
    } catch {
      if (!stopped) options.onError(pending);
      delay = 30_000;
    } finally {
      reading = false;
      if (!stopped) {
        options.onChecking(false);
        if (pending && options.isVisible()) timer = schedule(() => void refresh(), delay);
      }
    }
  }
  void refresh();
  return {
    visibilityChanged() {
      if (!options.isVisible()) pause();
      else if (pending || !started) void refresh();
    },
    stop() { stopped = true; pause(); },
  };
}
