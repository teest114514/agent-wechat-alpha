import React, { useEffect, useRef, useState } from "react";
import type { Connection } from "./connection.ts";
import type { Account } from "./session.ts";
import { desktopInvoke } from "./desktop.ts";
import { boundedRead, createReadQueue } from "./bounded-read.ts";
import { t } from "./i18n.ts";
import {
  matchesAccountProfile,
  readAccountKeyReadiness,
  watchPendingImageKey,
  type AccountKeyReadiness,
} from "./account-key-readiness.ts";

const queueReadiness = createReadQueue(2);

export function AccountKeyStatus({ connection, account }: { connection: Connection; account: Account }) {
  const [status, setStatus] = useState<AccountKeyReadiness | null>(null);
  const [checking, setChecking] = useState(true);
  const [failed, setFailed] = useState(false);
  const [retrying, setRetrying] = useState(false);
  const [attempt, setAttempt] = useState(0);
  const card = useRef<HTMLElement>(null);
  const nearViewport = useRef(false);
  useEffect(() => {
    const controller = new AbortController();
    setChecking(true);
    setFailed(false);
    setRetrying(false);
    const local = connection.desktopLocal === true &&
      connection.hubVersion?.target?.endsWith("-apple-darwin") === true &&
      Boolean(account.ownUsername?.trim());
    const watcher = watchPendingImageKey({
      read: () => boundedRead(
        signal => queueReadiness(() => readAccountKeyReadiness(
          () => boundedRead(
            request => connection.chatlog.getWcdbKeyReadiness(account.id, undefined, request),
            attempt ? 14_000 : 5_000, signal,
          ),
          local ? () => boundedRead(async request => {
            const dirs = await desktopInvoke<string[]>("desktop_wechat_profiles", { account: account.id });
            request.throwIfAborted();
            const matching = dirs.filter(dir => matchesAccountProfile(account.ownUsername!, dir));
            if (matching.length > 1) throw new Error("Ambiguous local profile");
            if (matching.length === 0) return null;
            return desktopInvoke<AccountKeyReadiness>("desktop_wechat_profile_readiness", {
              account: account.id, dataDir: matching[0],
            });
          }, attempt ? 12_000 : 4_000, signal) : undefined,
        ), signal),
        attempt ? 28_000 : 12_000, controller.signal,
      ),
      onValue(value) { setStatus(value); setFailed(false); setRetrying(false); },
      onError(automatic) { setStatus(null); setFailed(true); setRetrying(automatic); },
      onChecking: setChecking,
      isVisible: () => document.visibilityState !== "hidden" && nearViewport.current,
    });
    const wake = () => watcher.visibilityChanged();
    const observer = typeof IntersectionObserver === "undefined" ? undefined :
      new IntersectionObserver(entries => {
        nearViewport.current = !!entries[0]?.isIntersecting;
        wake();
      }, { rootMargin: "80px" });
    if (card.current && observer) observer.observe(card.current);
    else { nearViewport.current = true; wake(); }
    document.addEventListener("visibilitychange", wake);
    window.addEventListener("focus", wake);
    return () => {
      watcher.stop();
      observer?.disconnect();
      controller.abort();
      document.removeEventListener("visibilitychange", wake);
      window.removeEventListener("focus", wake);
    };
  }, [connection, account.id, account.ownUsername, attempt]);

  return <section ref={card} className="account-key-status" aria-label={t("wechatCapture.accountKeyTitle")} aria-live="polite">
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
