import { useCallback, useEffect, useRef } from "react";
import type { Connection } from "../connection.ts";
import { desktop, desktopInvoke } from "../desktop.ts";

export function useStartupReady(starting: boolean, error: string, connection: Connection | null, changingHub: boolean) {
  const startupReported = useRef(false);
  const reportStartupReady = useCallback(() => {
    if (!desktop || startupReported.current) return;
    startupReported.current = true;
    void desktopInvoke("desktop_performance_mark_ready").catch(() => {
      startupReported.current = false;
    });
  }, []);
  useEffect(() => {
    if (!starting && !error && (!connection || changingHub)) reportStartupReady();
  }, [starting, error, connection, changingHub, reportStartupReady]);
  return reportStartupReady;
}

export function useClientStartupReady(screen: string, account: string | null, selectedAccount: string | undefined, onStartupReady: () => void) {
  useEffect(() => {
    if (screen === "accounts" || screen === "login" ||
        (screen === "chats" && account === selectedAccount)) onStartupReady();
  }, [screen, account, selectedAccount, onStartupReady]);
}
