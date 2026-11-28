import type { Dispatch, SetStateAction } from "react";
import { desktopInvoke, type DesktopScreenshotMode, type DesktopScreenshotResult, type DesktopSettings } from "../desktop.ts";
import { t } from "../i18n.ts";

export function DesktopScreenshotSettings({ settings, setSettings, busy, action, setNotice }: {
  settings: DesktopSettings | null;
  setSettings: Dispatch<SetStateAction<DesktopSettings | null>>;
  busy: boolean;
  action: (operation: () => Promise<void>) => Promise<void>;
  setNotice: (notice: string) => void;
}) {
  const screenshot = {
    enabled: settings?.screenshotShortcutEnabled ?? true,
    mode: settings?.screenshotMode ?? "region",
    clipboardOnly: settings?.screenshotClipboardOnly ?? true,
  };
  function updateScreenshot(changes: Partial<typeof screenshot>) {
    const next = { ...screenshot, ...changes };
    void action(async () => {
      await desktopInvoke("desktop_screenshot_settings", { settings: next });
      setSettings((current) => current && ({
        ...current,
        screenshotShortcutEnabled: next.enabled,
        screenshotMode: next.mode,
        screenshotClipboardOnly: next.clipboardOnly,
      }));
    });
  }
  async function captureScreenshot() {
    await action(async () => {
      const result = await desktopInvoke<DesktopScreenshotResult>("desktop_capture_screenshot", {
        mode: screenshot.mode,
        clipboardOnly: screenshot.clipboardOnly,
      });
      setNotice(result.status === "cancelled"
        ? t("desktopUi.screenshotCancelled")
        : result.savedPath
          ? t("desktopUi.screenshotSaved", { path: result.savedPath })
          : t("desktopUi.screenshotCopied"));
    });
  }
  return (
    <section aria-label={t("desktopUi.screenshotSettings")}>
      <div className="setting">
        <strong>{t("desktopUi.screenshotSettings")}</strong>
        <button
          type="button"
          className="secondary"
          onClick={() => void captureScreenshot()}
          disabled={busy || !settings}
        >
          {t("desktopUi.captureScreenshotNow")}
        </button>
      </div>
      <label className="setting">
        <span>
          {t("desktopUi.screenshotShortcut")}
          <small>{t("desktopUi.screenshotShortcutHelp")}</small>
        </span>
        <input
          type="checkbox"
          checked={screenshot.enabled}
          disabled={busy || !settings}
          onChange={(event) => updateScreenshot({ enabled: event.target.checked })}
        />
      </label>
      <label className="setting">
        <span>{t("desktopUi.screenshotMode")}</span>
        <select
          value={screenshot.mode}
          disabled={busy || !settings}
          onChange={(event) => updateScreenshot({ mode: event.target.value as DesktopScreenshotMode })}
        >
          <option value="region">{t("desktopUi.screenshotModeRegion")}</option>
          <option value="fullscreen">{t("desktopUi.screenshotModeFullscreen")}</option>
        </select>
      </label>
      <label className="setting">
        <span>
          {t("desktopUi.screenshotClipboardOnly")}
          <small>{t("desktopUi.screenshotClipboardOnlyHelp")}</small>
        </span>
        <input
          type="checkbox"
          checked={screenshot.clipboardOnly}
          disabled={busy || !settings}
          onChange={(event) => updateScreenshot({ clipboardOnly: event.target.checked })}
        />
      </label>
    </section>
  );
}
