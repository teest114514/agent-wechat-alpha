import React, { useEffect, useRef, useState } from "react";
import { Channel } from "@tauri-apps/api/core";
import { boundedRead, createReadQueue } from "./bounded-read.ts";
import { desktopInvoke } from "./desktop.ts";
import { t } from "./i18n.ts";
import { Icon } from "./ui.tsx";

const stages = {
  starting: () => t("wechatCapture.starting"),
  waiting_login: () => t("wechatCapture.waitingLogin"),
  waiting_database: () => t("wechatCapture.waitingDatabase"),
  waiting_image: () => t("wechatCapture.waitingImage"),
  quitting: () => t("wechatCapture.quitting"),
  complete: () => t("wechatCapture.complete"),
  quit_existing: () => t("wechatCapture.quitExisting"),
  missing_frida: () => t("wechatCapture.missingFrida"),
  permission_denied: () => t("wechatCapture.permissionDenied"),
  quit_failed: () => t("wechatCapture.quitFailed"),
  timeout: () => t("wechatCapture.timeout"),
  cancelled: () => t("wechatCapture.cancelled"),
  failed: () => t("wechatCapture.failed"),
} as const;

const failureLabels = {
  noCandidate: () => t("wechatCapture.reasonNoCandidate"),
  unreadable: () => t("wechatCapture.reasonUnreadable"),
  shortPage: () => t("wechatCapture.reasonShortPage"),
  invalidKey: () => t("wechatCapture.reasonInvalidKey"),
  plaintext: () => t("wechatCapture.reasonPlaintext"),
};
type Progress = {
  stage: string; verified: number; total: number; image: boolean;
  candidateCount?: number; saltMatches?: number;
  failures?: Partial<Record<keyof typeof failureLabels, number>>;
};

type ProfileReadiness = {
  dataDir: string; state: "ready" | "partial" | "missing";
  verified: number; total: number; imagePresent: boolean; imageVerified: boolean;
  wechatRunning: boolean;
};
type ProfileCheck = { checking: boolean; value?: ProfileReadiness; error?: boolean };
const basename = (dir: string) => dir.split("/").filter(Boolean).pop() ?? dir;

export function WeChatPreparation({ account, cancel, proceed }: {
  account: string;
  cancel: () => void;
  proceed: (dataDir?: string) => void;
}) {
  const [profiles, setProfiles] = useState<string[]>([]);
  const [checks, setChecks] = useState<Record<string, ProfileCheck>>({});
  const [discovering, setDiscovering] = useState(true);
  const [discoveryError, setDiscoveryError] = useState(false);
  const [selected, setSelected] = useState("");
  const [consent, setConsent] = useState(false);
  const [busy, setBusy] = useState(false);
  const [using, setUsing] = useState("");
  const [progress, setProgress] = useState<Progress | null>(null);
  const [failed, setFailed] = useState(false);
  const [quitRequired, setQuitRequired] = useState(false);
  const job = useRef<string | null>(null);
  const alive = useRef(true);
  const generation = useRef(0);
  const queue = useRef(createReadQueue(2));
  const lifetime = useRef<AbortController | null>(null);

  async function checkProfile(dir: string, request = generation.current) {
    if (alive.current) setChecks((old) => ({ ...old, [dir]: { ...old[dir], checking: true } }));
    try {
      const value = await boundedRead(signal => queue.current(() =>
        desktopInvoke<ProfileReadiness>("desktop_wechat_profile_readiness", {
          account, dataDir: dir,
        }), signal), 24_000, lifetime.current?.signal);
      if (!alive.current || request !== generation.current) return;
      if (value.dataDir !== dir) throw new Error("Profile mismatch");
      setChecks((old) => ({ ...old, [dir]: { checking: false, value } }));
      return value;
    } catch {
      if (alive.current && request === generation.current)
        setChecks((old) => ({ ...old, [dir]: { checking: false, error: true } }));
    }
  }

  async function discover() {
    const request = ++generation.current;
    setDiscovering(true);
    setDiscoveryError(false);
    try {
      const dirs = await boundedRead(
        () => desktopInvoke<string[]>("desktop_wechat_profiles", { account }),
        6_000, lifetime.current?.signal,
      );
      if (!alive.current || request !== generation.current) return;
      setProfiles(dirs);
      await Promise.all(dirs.map((dir) => checkProfile(dir, request)));
    } catch {
      if (alive.current && request === generation.current) setDiscoveryError(true);
    } finally {
      if (alive.current && request === generation.current) setDiscovering(false);
    }
  }

  useEffect(() => {
    alive.current = true;
    const controller = new AbortController();
    lifetime.current = controller;
    void discover();
    return () => {
      controller.abort();
      lifetime.current = null;
      alive.current = false;
      generation.current++;
      if (job.current) void desktopInvoke("desktop_cancel_wechat_capture", { captureId: job.current }).catch(() => {});
    };
  }, [account]);

  function begin(dir: string) {
    if (job.current || using) return;
    setSelected(dir);
    setConsent(false);
    setProgress(null);
    setFailed(false);
    setQuitRequired(false);
  }

  async function usePrepared(dir: string) {
    if (job.current || using || progress?.stage === "quit_failed") return;
    setUsing(dir);
    setQuitRequired(false);
    try {
      const ready = await checkProfile(dir);
      if (!alive.current || !ready || ready.state !== "ready") return;
      if (ready.wechatRunning) { setQuitRequired(true); return; }
      proceed(dir);
    } finally {
      if (alive.current) setUsing("");
    }
  }

  async function capture() {
    if (job.current || using || !consent || !profiles.includes(selected)) return;
    const id = crypto.randomUUID();
    const dir = selected;
    job.current = id;
    setBusy(true);
    setFailed(false);
    setProgress({ stage: "starting", verified: 0, total: 0, image: false });
    const events = new Channel<Progress>();
    events.onmessage = (value) => {
      if (alive.current && job.current === id) setProgress(value);
    };
    try {
      const result = await desktopInvoke<Progress>("desktop_capture_wechat_keys", {
        account, dataDir: dir, captureId: id, events,
      });
      if (alive.current) setProgress(result);
    } catch {
      if (alive.current) setFailed(true);
    } finally {
      if (alive.current) await checkProfile(dir);
      if (job.current === id) job.current = null;
      if (alive.current) setBusy(false);
    }
  }

  const stage = progress?.stage as keyof typeof stages | undefined;
  const done = !busy && !failed && stage === "complete" && checks[selected]?.value?.state === "ready";
  const locked = busy || Boolean(using);
  return (
    <>
      <button type="button" className="step-back" disabled={locked} onClick={cancel}>
        <Icon name="back" /> {t("main.back")}
      </button>
      <div className="welcome-heading">
        <h1>{t("wechatPreparation.title")}</h1>
        <p>{t("wechatCapture.profileIntro")}</p>
      </div>
      <div className="wechat-profile-list" role="list" aria-label={t("wechatCapture.profileList")}>
        {profiles.map((dir) => {
          const check = checks[dir];
          const ready = check?.value;
          return <article role="listitem" className="wechat-profile-card" key={dir}
            aria-label={basename(dir)} data-selected={dir === selected}>
            <header>
              <strong title={dir}>{basename(dir)}</strong>
              <span className="wechat-profile-badge" data-state={check?.checking ? "checking" : check?.error ? "unknown" : ready?.state}>
                {check?.checking ? t("wechatCapture.profileChecking") : check?.error || !ready
                  ? t("wechatCapture.profileUnknown") : ready.state === "ready"
                    ? t("wechatCapture.profileReady") : ready.state === "partial"
                      ? t("wechatCapture.profilePartial") : t("wechatCapture.profileMissing")}
              </span>
            </header>
            {ready && !check?.checking && <>
              <p>{t("wechatCapture.coverage", { verified: ready.verified, total: ready.total })}</p>
              <p>{t(ready.imageVerified ? "wechatCapture.imageReady" : "wechatCapture.imagePending")}</p>
            </>}
            {check?.error && <p>{t("wechatCapture.profileCheckFailed")}</p>}
            <div className="wechat-profile-actions">
              <button type="button" className="secondary" disabled={locked || check?.checking}
                onClick={() => begin(dir)}>
                {t(ready?.state === "ready" ? "wechatCapture.reacquire" : "wechatCapture.openCapture")}
              </button>
              {ready?.state === "ready" && <button type="button" className="secondary"
                disabled={locked || check?.checking || stage === "quit_failed"} onClick={() => void usePrepared(dir)}>
                {t("wechatCapture.useProfile")}
              </button>}
            </div>
          </article>;
        })}
      </div>
      {discovering && <p className="field-help">{t("wechatCapture.profileChecking")}</p>}
      {discoveryError && <p role="alert" className="field-help">{t("wechatCapture.profileCheckFailed")}</p>}
      {!discovering && !discoveryError && profiles.length === 0 &&
        <p className="field-help">{t("wechatCapture.noProfiles")}</p>}
      <button type="button" className="quiet-button" disabled={locked || discovering}
        onClick={() => void discover()}>{t("wechatCapture.refresh")}</button>
      {quitRequired && <p role="alert" className="field-help">{t("wechatCapture.quitBeforeContinue")}</p>}
      {selected && <section className="wechat-capture-flow" aria-label={t("wechatCapture.captureFlow")}>
        <h2>{t("wechatCapture.selectedProfile", { profile: basename(selected) })}</h2>
        <p className="field-help">{t("wechatCapture.intro")}</p>
        <details open={!progress}>
          <summary>{t("wechatCapture.instructions")}</summary>
        <ol className="wechat-preparation-steps">
          <li>{t("wechatCapture.stepProfile")}</li>
          <li>{t("wechatCapture.stepLogin")}</li>
          <li>{t("wechatCapture.stepImage")}</li>
          <li>{t("wechatCapture.stepQuit")}</li>
        </ol>
        </details>
        {!done && <label className="wechat-capture-consent">
          <input type="checkbox" checked={consent} disabled={locked}
            onChange={(event) => setConsent(event.target.checked)} />
          <span>{t("wechatCapture.consent")}</span>
        </label>}
        {progress && (
          <div role="status" aria-live="polite" className="field-help">
            <p>{stage && stage in stages ? stages[stage]() : t("wechatCapture.failed")}</p>
            <p>{t("wechatCapture.coverage", { verified: progress.verified, total: progress.total })}</p>
            <p>{t("wechatCapture.candidates", {
              candidates: progress.candidateCount ?? 0, matched: progress.saltMatches ?? 0,
            })}</p>
            {progress.candidateCount === 0 && !done && <p>{t("wechatCapture.noCandidates")}</p>}
            <ul>{(Object.keys(failureLabels) as (keyof typeof failureLabels)[]).map((reason) =>
              (progress.failures?.[reason] ?? 0) > 0 && <li key={reason}>
                {failureLabels[reason]()}：{progress.failures![reason]}
              </li>,
            )}</ul>
            <p>{t(progress.image ? "wechatCapture.imageReady" : "wechatCapture.imagePending")}</p>
          </div>
        )}
        {failed && <p role="alert" className="field-help">{t("wechatCapture.retryHint")}</p>}
        {done ? (
          <button type="button" className="continue-button" disabled={locked}
            onClick={() => void usePrepared(selected)}>{t("wechatCapture.continue")}</button>
        ) : busy ? (
          <button type="button" className="quiet-button" onClick={() => {
            void desktopInvoke("desktop_cancel_wechat_capture", { captureId: job.current }).catch(() => {});
          }}>{t("automation.cancel")}</button>
        ) : (
          <button type="button" className="continue-button" disabled={!consent || locked}
            onClick={() => void capture()}>{t("wechatCapture.start")}</button>
        )}
      </section>}
      {!busy && <button type="button" className="quiet-button" disabled={locked || stage === "quit_failed"}
        onClick={() => proceed()}>{t("wechatPreparation.skip")}</button>}
    </>
  );
}
