import { useCallback, useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button } from "./ui.tsx";
import { desktopInvoke } from "./desktop.ts";
import { formatLocale, t } from "./i18n.ts";
import "./performance-monitor.css";

type ProcessRow = {
  pid: number;
  parentPid: number;
  name: string;
  role: "desktop" | "hub" | "media" | "screenshot" | "helper";
  cpuPercent: number;
  residentBytes: number;
};
type IoBytes = { readBytes: number; writtenBytes: number };
type Runtime = {
  startup: { readyMs: number | null; hubMs: number | null };
  diskIo: {
    desktop: IoBytes | null; hub: IoBytes | null; webkit: IoBytes | null;
    total: IoBytes | null; webkitOnline: boolean;
  };
};
type DiskUsage = { logicalBytes: number; allocatedBytes: number; files: number };
type Storage = {
  categories: Record<string, DiskUsage>;
  partial: boolean;
  skippedEntries: number;
};
const kinds = [
  "app", "profileDatabases", "historyMirror", "hubState", "media", "cache",
  "webview", "logs", "backups", "config", "other",
] as const;
const EMPTY: DiskUsage = { allocatedBytes: 0, logicalBytes: 0, files: 0 };
const PROCESS_INTERVAL = 2500;
const POLL_COMMAND = "desktop_performance_processes";
const STORAGE_COMMAND = "desktop_performance_storage";
const RUNTIME_COMMAND = "desktop_performance_runtime";

function amount(bytes: number) {
  const formats = ["B", "KiB", "MiB", "GiB", "TiB"];
  let unit = 0;
  while (bytes >= 1024 && unit < formats.length - 1) {
    bytes /= 1024;
    unit++;
  }
  return `${bytes.toLocaleString(formatLocale(), { maximumFractionDigits: unit ? 1 : 0 })} ${formats[unit]}`;
}

function duration(value: number) {
  const locale = formatLocale();
  return value < 1000
    ? t("performanceMonitor.milliseconds", { time: value.toLocaleString(locale) })
    : t("performanceMonitor.seconds", {
      time: (value / 1000).toLocaleString(locale, { maximumFractionDigits: 2 }),
    });
}

export function PerformanceMonitor() {
  const [open, setOpen] = useState(false);
  return (
    <details className="performance-monitor" onToggle={event => setOpen(event.currentTarget.open)}>
      <summary>{t("performanceMonitor.title")}</summary>
      {open && <PerformanceReadout />}
    </details>
  );
}

/** Direct entry for the desktop rail; unmounting stops the sampler. */
export function PerformanceMonitorDialog({ close }: { close: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const title = useId();
  useEffect(() => {
    const dialog = ref.current;
    const previous = document.activeElement;
    dialog?.showModal();
    return () => {
      dialog?.close();
      if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
    };
  }, []);
  return createPortal(
    <dialog
      ref={ref}
      className="modal settings-modal performance-dialog"
      aria-labelledby={title}
      onCancel={event => { event.preventDefault(); close(); }}
      onClick={event => { if (event.target === event.currentTarget) close(); }}
    >
      <div className="modal-head">
        <h2 id={title}>{t("performanceMonitor.title")}</h2>
        <Button icon="close" label={t("contactsUi.close")} onClick={close} />
      </div>
      <div className="modal-body"><PerformanceReadout /></div>
    </dialog>,
    document.body,
  );
}

function PerformanceReadout() {
  const runtimeTitle = useId();
  const ioTitle = useId();
  const processesTitle = useId();
  const storageTitle = useId();
  const [rows, setRows] = useState<ProcessRow[] | null>(null);
  const [unsupported, setUnsupported] = useState(false);
  const [processError, setProcessError] = useState(false);
  const [runtime, setRuntime] = useState<Runtime | null>(null);
  const [runtimeError, setRuntimeError] = useState(false);
  const [storage, setStorage] = useState<Storage | null>(null);
  const [scanError, setScanError] = useState(false);
  const [scanning, setScanning] = useState(true);
  const scan = useCallback(async () => {
    setScanning(true);
    setScanError(false);
    try {
      setStorage(await desktopInvoke<Storage | null>(STORAGE_COMMAND));
    } catch {
      setScanError(true);
    } finally {
      setScanning(false);
    }
  }, []);

  useEffect(() => {
    let stopped = false;
    let running = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const clearTimer = () => { clearTimeout(timer); timer = undefined; };
    async function sample() {
      clearTimer();
      if (stopped || running || document.hidden) return;
      running = true;
      let available = true;
      try {
        await Promise.all([
          desktopInvoke<ProcessRow[] | null>(POLL_COMMAND).then(list => {
            if (!stopped) {
              available = list !== null;
              setUnsupported(!available);
              setRows(list);
              setProcessError(false);
            }
          }, () => { if (!stopped) setProcessError(true); }),
          desktopInvoke<Runtime>(RUNTIME_COMMAND).then(detail => {
            if (!stopped) { setRuntime(detail); setRuntimeError(!detail); }
          }, () => { if (!stopped) setRuntimeError(true); }),
        ]);
      } finally {
        running = false;
        if (!stopped && available && !document.hidden) timer = setTimeout(() => void sample(), PROCESS_INTERVAL);
      }
    }
    const visibilityChanged = () => { if (document.hidden) clearTimer(); else void sample(); };
    document.addEventListener("visibilitychange", visibilityChanged);
    void sample();
    return () => {
      stopped = true;
      clearTimer();
      document.removeEventListener("visibilitychange", visibilityChanged);
    };
  }, []);

  useEffect(() => { void scan(); }, [scan]);

  if (unsupported) return <p>{t("performanceMonitor.unsupported")}</p>;
  const drive = Object.values(storage?.categories ?? {}).reduce((sum, item) => ({
    allocatedBytes: sum.allocatedBytes + item.allocatedBytes,
    logicalBytes: sum.logicalBytes + item.logicalBytes,
    files: sum.files + item.files,
  }), EMPTY);
  const cpu = (rows ?? []).reduce((total, row) => total + row.cpuPercent, 0);
  const rss = (rows ?? []).reduce((total, row) => total + row.residentBytes, 0);
  const roles: Record<ProcessRow["role"], string> = {
    desktop: t("performanceMonitor.roles.desktop"),
    hub: t("performanceMonitor.roles.hub"),
    media: t("performanceMonitor.roles.media"),
    screenshot: t("performanceMonitor.roles.screenshot"),
    helper: t("performanceMonitor.roles.helper"),
  };
  const categories: Record<(typeof kinds)[number], string> = {
    app: t("performanceMonitor.categories.app"),
    profileDatabases: t("performanceMonitor.categories.profileDatabases"),
    historyMirror: t("performanceMonitor.categories.historyMirror"),
    hubState: t("performanceMonitor.categories.hubState"),
    media: t("performanceMonitor.categories.media"),
    cache: t("performanceMonitor.categories.cache"),
    webview: t("performanceMonitor.categories.webview"),
    logs: t("performanceMonitor.categories.logs"),
    backups: t("performanceMonitor.categories.backups"),
    config: t("performanceMonitor.categories.config"),
    other: t("performanceMonitor.categories.other"),
  };
  const formatCpu = (number: number) =>
    (number / 100).toLocaleString(formatLocale(), { style: "percent", maximumFractionDigits: 1 });

  const ready = runtime?.startup.readyMs;
  const hubReady = runtime?.startup.hubMs;
  const showBytes = (value: number | null | undefined) =>
    value == null ? t("performanceMonitor.metricUnavailable") : amount(value);

  return <div className="performance-content">
    <section aria-labelledby={runtimeTitle}>
      <h2 id={runtimeTitle}>{t("performanceMonitor.sessionTitle")}</h2>
      <dl className="performance-metrics">
        <div><dt>{t("performanceMonitor.startupTime")}</dt>
          <dd>{ready == null
            ? t(runtimeError ? "performanceMonitor.metricUnavailable" : "performanceMonitor.startupPending")
            : duration(ready)}</dd></div>
        {hubReady != null && <div><dt>{t("performanceMonitor.hubStartupTime")}</dt>
          <dd>{duration(hubReady)}</dd></div>}
      </dl>
      {runtimeError && runtime && <p role="status">{t("performanceMonitor.runtimeStale")}</p>}
      <p className="performance-hint">{t("performanceMonitor.startupNote")}</p>
    </section>
    <section aria-labelledby={ioTitle}>
      <h2 id={ioTitle}>{t("performanceMonitor.ioTitle")}</h2>
      <div className="performance-table">
        <table>
          <thead><tr>
            <th scope="col">{t("performanceMonitor.ioProcess")}</th>
            <th scope="col">{t("performanceMonitor.ioRead")}</th>
            <th scope="col">{t("performanceMonitor.ioWritten")}</th>
          </tr></thead>
          <tbody>
            {([
              [t("performanceMonitor.ioDesktop"), runtime?.diskIo?.desktop],
              [t("performanceMonitor.ioHub"), runtime?.diskIo?.hub],
              [t("performanceMonitor.ioWebkit"), runtime?.diskIo?.webkit],
            ] as const).map(([label, value]) => <tr key={label}>
              <th scope="row">{label}</th><td>{showBytes(value?.readBytes)}</td>
              <td>{showBytes(value?.writtenBytes)}</td>
            </tr>)}
          </tbody>
          <tfoot><tr>
            <th scope="row">{t("performanceMonitor.ioTotal")}</th>
            <td>{showBytes(runtime?.diskIo?.total?.readBytes)}</td>
            <td>{showBytes(runtime?.diskIo?.total?.writtenBytes)}</td>
          </tr></tfoot>
        </table>
      </div>
      {!runtime?.diskIo?.webkitOnline && <p role="status">{t(runtime?.diskIo?.webkit
        ? "performanceMonitor.ioWebkitLastSample" : "performanceMonitor.ioWebkitUnavailable")}</p>}
      <p className="performance-hint">{t("performanceMonitor.ioNote")}</p>
    </section>
    <section aria-labelledby={processesTitle}>
      <h2 id={processesTitle}>{t("performanceMonitor.processes")}</h2>
      <p>{t("performanceMonitor.scope")}</p>
      {processError && <p role="status">{t(rows ? "performanceMonitor.processStale" : "performanceMonitor.processError")}</p>}
      {!rows && !processError && <p role="status">{t("performanceMonitor.sampling")}</p>}
      {rows && <>
        <p className="performance-totals">
          {t("performanceMonitor.processTotal", { count: rows.length, cpu: formatCpu(cpu), rss: amount(rss) })}
        </p>
        <div className="performance-table">
          <table>
            <thead><tr>
              <th scope="col">{t("performanceMonitor.process")}</th>
              <th scope="col">{t("performanceMonitor.pid")}</th>
              <th scope="col">{t("performanceMonitor.cpu")}</th>
              <th scope="col">{t("performanceMonitor.rss")}</th>
            </tr></thead>
            <tbody>{rows.map(row => <tr key={row.pid}>
              <th scope="row">
                <strong>{row.name}</strong>
                <small>{roles[row.role] ?? roles.helper}</small>
              </th>
              <td className="performance-pid">
                {row.pid}<small>{t("performanceMonitor.parent", { pid: row.parentPid })}</small>
              </td>
              <td>{formatCpu(row.cpuPercent)}</td>
              <td>{amount(row.residentBytes)}</td>
            </tr>)}</tbody>
          </table>
        </div>
      </>}
      <p className="performance-hint">{t("performanceMonitor.cpuNote")}</p>
    </section>
    <section aria-labelledby={storageTitle}>
      <div className="performance-section-heading">
        <h2 id={storageTitle}>{t("performanceMonitor.storage")}</h2>
        <button type="button" className="secondary" disabled={scanning} onClick={() => void scan()}>
          {t("performanceMonitor.refresh")}
        </button>
      </div>
      {scanning && <p role="status">{t("performanceMonitor.scanning")}</p>}
      {scanError && <p role="status">{t(storage ? "performanceMonitor.scanStale" : "performanceMonitor.scanError")}</p>}
      {storage && <>
        {storage.partial && <p role="status">{t("performanceMonitor.partial")}</p>}
        <div className="performance-table">
          <table>
            <thead><tr>
              <th scope="col">{t("performanceMonitor.category")}</th>
              <th scope="col">{t("performanceMonitor.allocated")}</th>
              <th scope="col">{t("performanceMonitor.logical")}</th>
              <th scope="col">{t("performanceMonitor.files")}</th>
            </tr></thead>
            <tbody>{kinds.map(kind => {
              const value = storage.categories[kind] ?? EMPTY;
              return <tr key={kind}>
                <th scope="row">{categories[kind]}</th>
                <td>{amount(value.allocatedBytes)}</td>
                <td>{amount(value.logicalBytes)}</td>
                <td>{value.files.toLocaleString(formatLocale())}</td>
              </tr>;
            })}</tbody>
            <tfoot><tr>
              <th scope="row">{t("performanceMonitor.total")}</th>
              <td>{amount(drive.allocatedBytes)}</td>
              <td>{amount(drive.logicalBytes)}</td>
              <td>{drive.files.toLocaleString(formatLocale())}</td>
            </tr></tfoot>
          </table>
        </div>
      </>}
      <p className="performance-hint">{t("performanceMonitor.diskNote")}</p>
    </section>
  </div>;
}
