import React, { useEffect, useState } from "react";
import type { Connection } from "./connection.ts";
import type { Account } from "./session.ts";
import { desktopInvoke } from "./desktop.ts";
import { t } from "./i18n.ts";
import {
  matchesAccountProfile,
  readAccountKeyReadiness,
  watchPendingImageKey,
  type AccountKeyReadiness,
} from "./account-key-readiness.ts";

export function AccountKeyStatus({ connection, account }: { connection: Connection; account: Account }) {
  const [status, setStatus] = useState<AccountKeyReadiness | null>(null);
  const [checking, setChecking] = useState(true);
  const [failed, setFailed] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    setChecking(true);
    setFailed(false);
    setRetrying(false);
    const local = connection.desktopLocal === true &&
      connection.hubVersion?.target?.endsWith("-apple-darwin") === true &&
      Boolean(account.ownUsername?.trim());
    const watcher = watchPendingImageKey({
      read: () => readAccountKeyReadiness(
        () => connection.chatlog.getWcdbKeyReadiness(account.id, undefined, controller.signal),
        local ? async () => {
          if (controller.signal.aborted) return null;
          const dirs = await desktopInvoke<string[]>("desktop_wechat_profiles", { account: account.id });
          if (controller.signal.aborted) return null;
          const matching = dirs.filter(dir => matchesAccountProfile(account.ownUsername!, dir));
          if (matching.length > 1) throw new Error("Ambiguous local profile");
          if (matching.length === 0) return null;
          return desktopInvoke<AccountKeyReadiness>("desktop_wechat_profile_readiness", {
            account: account.id, dataDir: matching[0],
          });
        } : undefined,
      ),
      onValue(value) { setStatus(value); setFailed(false); setRetrying(false); },
      onError(automatic) { setStatus(null); setFailed(true); setRetrying(automatic); },
      onChecking: setChecking,
      isVisible: () => document.visibilityState !== "hidden",
    });
    const wake = () => watcher.visibilityChanged();
    document.addEventListener("visibilitychange", wake);
    window.addEventListener("focus", wake);
    return () => {
      watcher.stop();
      controller.abort();
      document.removeEventListener("visibilitychange", wake);
      window.removeEventListener("focus", wake);
    };
  }, [connection, account.id, account.ownUsername, attempt]);

  return <section className="account-key-status" aria-label={t("wechatCapture.accountKeyTitle")} aria-live="polite">
    <header>
      <span>{t("wechatCapture.accountKeyTitle")}</span>
      <span className="wechat-profile-badge" data-state={checking ? "checking" : failed ? "unknown" : status?.state}>
        {checking ? t("wechatCapture.profileChecking") : failed || !status
          ? t("wechatCapture.profileUnknown") : status.state === "ready"
            ? t("wechatCapture.profileReady") : status.state === "partial"
              ? t("wechatCapture.profilePartial") : t("wechatCapture.profileMissing")}
      </span>
      <button type="button" disabled={checking} onClick={() => setAttempt(value => value + 1)}>
        {t("wcdbSync.recheck")}
      </button>
    </header>
    {!checking && status && <>
      <p>{t("wechatCapture.coverage", { verified: status.verified, total: status.total })}</p>
      <p>{t(status.imageVerified ? "wechatCapture.imageReady" : status.imagePresent
        ? "wechatCapture.imageSavedUnverified" : "wechatCapture.imagePending")}</p>
      {status.imagePresent && !status.imageVerified && <p>{t("wechatCapture.imageAutoHint")}</p>}
    </>}
    {!checking && failed && <p>{t(retrying ? "wechatCapture.imageAutoRetry" : "wechatCapture.profileCheckFailed")}</p>}
  </section>;
}
