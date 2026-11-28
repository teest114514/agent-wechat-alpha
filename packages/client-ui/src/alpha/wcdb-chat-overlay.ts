import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import type { ForwardRecord, MessageSyncDiff, NativeMessage, NativeWcdbMessage, RecalledSnapshot, StickerOverlay, ThreadWcdbOverlay } from "@agent-wechat/shared";
import type { Connection } from "../connection.ts";
import type { HistoryPage } from "../history-paging.ts";
import type { SessionState } from "../session.ts";

export type TimestampFormat = {
  date: (value: string | null) => Date;
  time: (value: string | null) => string;
};

export function useWcdbThreadOverlay(
  connection: Connection,
  state: Pick<SessionState, "account" | "selected" | "messages" | "nextMessages" | "loading">,
  timestamps: TimestampFormat,
) {
  const { session } = connection;
  const { date } = timestamps;
  const [wcdbRefreshTick, setWcdbRefreshTick] = useState(0);
  const [wcdbOverlay, setWcdbOverlay] = useState<ThreadWcdbOverlay | null>(null);
  const [olderNativePages, setOlderNativePages] = useState<ThreadWcdbOverlay[]>([]);
  const nativeTail = olderNativePages.at(-1) ?? wcdbOverlay;
  const nativeHasMore = !!nativeTail?.hasMoreNative;
  const nativeNextCursor = nativeTail?.oldestNativeCursor ?? null;
  const [loadingOlderNative, setLoadingOlderNative] = useState(false);
  // Async paging reads the same history that is published to React, even
  // before React renders it. Replacing the scope fences old responses.
  type WcdbHistory = {
    account: string;
    thread: string;
    head: ThreadWcdbOverlay | null;
    older: ThreadWcdbOverlay[];
  };
  const wcdbHistory = useRef<WcdbHistory | null>(null);
  useLayoutEffect(() => {
    wcdbHistory.current = state.account && state.selected
      ? { account: state.account, thread: state.selected, head: null, older: [] }
      : null;
    setWcdbOverlay(null);
    setOlderNativePages([]);
    setLoadingOlderNative(false);
    return () => { wcdbHistory.current = null; };
  }, [connection, state.account, state.selected]);

  useEffect(() => {
    const account = state.account;
    if (!account) return;
    const stopEvents = session.onEvent((event, eventAccount) => {
      if (eventAccount !== account) return;
      if (event.kind === "wcdb.source_changed") {
        const history = wcdbHistory.current;
        if (history?.account === account) {
          wcdbHistory.current = { ...history, head: null, older: [] };
          setWcdbOverlay(null);
          setOlderNativePages([]);
          setLoadingOlderNative(false);
          setWcdbRefreshTick((n) => n + 1);
        }
      } else if (event.kind === "wcdb.synced") {
        const selected = session.snapshot().selected;
        const threadIds = Array.isArray(event.data.threadIds)
          ? (event.data.threadIds as unknown[]).filter(
              (id): id is string => typeof id === "string",
            )
          : null;
        const truncated = event.data.threadIdsTruncated === true;
        if (
          !threadIds ||
          truncated ||
          (selected !== null && threadIds.includes(selected))
        ) {
          setWcdbRefreshTick((n) => n + 1);
        }
      }
    });
    const stopGaps = session.onEventGap((eventAccount) => {
      if (eventAccount === account) setWcdbRefreshTick((n) => n + 1);
    });
    return () => {
      stopEvents();
      stopGaps();
    };
  }, [session, state.account]);

  function isCurrentWcdbHistory(history: WcdbHistory, signal?: AbortSignal) {
    const current = session.snapshot();
    return !signal?.aborted && wcdbHistory.current === history &&
      current.account === history.account && current.selected === history.thread;
  }
  function publishWcdbHead(history: WcdbHistory, overlay: ThreadWcdbOverlay) {
    history.head = overlay;
    setWcdbOverlay(overlay);
  }
  useEffect(() => {
    const history = wcdbHistory.current;
    if (!history) return;
    const controller = new AbortController();
    const limit = Math.min(500, Math.max(200, state.messages.length + 100));
    const timer = setTimeout(() => {
      void connection.chatlog
        .getThreadWcdbOverlay(history.account, history.thread, controller.signal, {
          limit,
        })
        .then((overlay) => {
          if (isCurrentWcdbHistory(history, controller.signal)) {
            publishWcdbHead(history, overlay);
          }
        })
        .catch(() => {
          /* Keep the last successful overlay if refresh fails. */
        });
    }, 120);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  }, [connection, state.account, state.selected, state.messages.length, wcdbRefreshTick]);

  function wcdbPageCursor(history: WcdbHistory) {
    const tail = history.older.at(-1) ?? history.head;
    return tail?.hasMoreNative ? tail.oldestNativeCursor : null;
  }
  async function appendOlderWcdbPage(
    history: WcdbHistory,
    cursor: NonNullable<ThreadWcdbOverlay["oldestNativeCursor"]>,
    signal?: AbortSignal,
  ) {
    const page = await connection.chatlog.getThreadWcdbOverlay(
      history.account, history.thread, signal, { limit: 200, ...cursor },
    );
    if (!isCurrentWcdbHistory(history, signal)) return;
    const currentCursor = wcdbPageCursor(history);
    if (currentCursor?.beforeTs !== cursor.beforeTs ||
        currentCursor.beforeLocalId !== cursor.beforeLocalId) return;
    history.older = [...history.older, page];
    setOlderNativePages(history.older);
  }
  async function loadOlderNative() {
    const history = wcdbHistory.current;
    if (!history || !isCurrentWcdbHistory(history) || loadingOlderNative) return;
    const cursor = wcdbPageCursor(history);
    if (!cursor) return;
    setLoadingOlderNative(true);
    try {
      await appendOlderWcdbPage(history, cursor);
    } catch {
      /* Keep existing history if older page fails */
    } finally {
      if (isCurrentWcdbHistory(history)) setLoadingOlderNative(false);
    }
  }
  async function revealExternal(id: string, signal: AbortSignal) {
    const separator = id.lastIndexOf(":");
    if (!id.startsWith("wcdb:") || separator <= 5 || separator === id.length - 1) return false;
    const threadId = id.slice(5, separator);
    const serverId = id.slice(separator + 1);
    const history = wcdbHistory.current;
    if (!history || !state.account || history.account !== state.account ||
        state.selected !== threadId || history.thread !== threadId) return false;
    const current = () => isCurrentWcdbHistory(history, signal);
    const containsMessage = (overlay: ThreadWcdbOverlay | null) =>
      overlay?.nativeOnlyMessages.some((message) => message.serverId === serverId);
    const found = () =>
      containsMessage(history.head) || history.older.some(containsMessage);

    if (!current()) return false;
    if (found()) return true;
    if (!history.head) {
      const head = await connection.chatlog.getThreadWcdbOverlay(
        history.account, threadId, signal, { limit: 200 },
      );
      if (!current()) return false;
      if (!history.head) publishWcdbHead(history, head);
      if (found()) return true;
    }
    for (let page = 0; page < 5 && current(); page++) {
      const cursor = wcdbPageCursor(history);
      if (!cursor) break;
      await appendOlderWcdbPage(history, cursor, signal);
      if (!current()) return false;
      if (found()) return true;
      const next = wcdbPageCursor(history);
      if (next?.beforeTs === cursor.beforeTs && next.beforeLocalId === cursor.beforeLocalId) break;
    }
    return false;
  }
  const allWcdbOverlays = useMemo(
    () => (wcdbOverlay ? [wcdbOverlay, ...olderNativePages] : olderNativePages),
    [wcdbOverlay, olderNativePages],
  );
  const diffByServerId = useMemo(() => {
    const map = new Map<string, MessageSyncDiff>();
    for (const ov of allWcdbOverlays) {
      for (const d of ov.diffs ?? []) {
        if (!map.has(d.serverId)) map.set(d.serverId, d);
      }
    }
    return map;
  }, [allWcdbOverlays]);
  const snapshotByServerId = useMemo(() => {
    const map = new Map<string, RecalledSnapshot>();
    for (const ov of allWcdbOverlays) {
      for (const s of ov.recalledSnapshots ?? []) map.set(s.serverId, s);
    }
    return map;
  }, [allWcdbOverlays]);
  const stickersByServerId = useMemo(() => {
    const map: Record<string, StickerOverlay> = {};
    for (const ov of allWcdbOverlays) {
      if (ov.stickersByServerId) Object.assign(map, ov.stickersByServerId);
    }
    return map;
  }, [allWcdbOverlays]);
  const forwardsByServerId = useMemo(() => {
    const map: Record<string, ForwardRecord> = {};
    for (const ov of allWcdbOverlays) {
      if (ov.forwardsByServerId) Object.assign(map, ov.forwardsByServerId);
    }
    return map;
  }, [allWcdbOverlays]);
  const hasWcdbHighlights = useMemo(
    () =>
      allWcdbOverlays.some(
        (ov) =>
          (ov.diffs?.some(
            (d) =>
              d.kind === "native_only" ||
              d.kind === "agent_only" ||
              d.nativeRecalled ||
              d.agentRecalled,
          ) ?? false) ||
          (ov.nativeOnlyMessages?.length ?? 0) > 0 ||
          (ov.recalledSnapshots?.length ?? 0) > 0,
      ),
    [allWcdbOverlays],
  );
  const mergedTimeline = useMemo(() => {
    type TimelineEntry =
      | { kind: "agent"; ts: number; order: number; createdAt: string | null; message: NativeMessage }
      | { kind: "native"; ts: number; order: number; createdAt: string; message: NativeWcdbMessage };
    const entries: TimelineEntry[] = [];
    state.messages.forEach((m, idx) => {
      entries.push({
        kind: "agent",
        ts: date(m.createdAt).getTime(),
        order: idx,
        createdAt: m.createdAt,
        message: m,
      });
    });
    const seenServerIds = new Set(
      state.messages.map((m) => m.serverId).filter(Boolean),
    );
    for (const ov of allWcdbOverlays) {
      for (const nm of ov.nativeOnlyMessages ?? []) {
        if (seenServerIds.has(nm.serverId)) continue;
        seenServerIds.add(nm.serverId);
        entries.push({
          kind: "native",
          ts: nm.createdAt * 1000,
          order: nm.localId,
          createdAt: String(nm.createdAt),
          message: nm,
        });
      }
    }
    entries.sort((a, b) => a.ts - b.ts || a.order - b.order);
    return entries;
  }, [state.messages, allWcdbOverlays, date]);

  const history: HistoryPage = {
    hasMore: !!state.nextMessages || nativeHasMore,
    loading: state.loading || loadingOlderNative,
    load: async () => {
      const tasks: Promise<unknown>[] = [];
      if (state.nextMessages) tasks.push(session.older());
      if (nativeHasMore && nativeNextCursor && !loadingOlderNative) {
        tasks.push(loadOlderNative());
      }
      await Promise.all(tasks);
    },
  };

  return {
    history,
    refresh: () => setWcdbRefreshTick((n) => n + 1),
    revealExternal,
    hasWcdbHighlights,
    firstEntry: mergedTimeline[0],
    isEmpty: mergedTimeline.length === 0,
    timestamps,
    mergedTimeline,
    diffByServerId,
    snapshotByServerId,
    stickersByServerId,
    forwardsByServerId,
  };
}

export type WcdbThreadOverlay = ReturnType<typeof useWcdbThreadOverlay>;
