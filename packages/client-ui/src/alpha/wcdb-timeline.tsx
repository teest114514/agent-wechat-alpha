import { useEffect, useMemo, useState, type ComponentType, type ReactNode } from "react";
import type { ForwardRecord, MessageSyncDiff, NativeMessage, NativeWcdbMessage, RecalledSnapshot, StickerOverlay } from "@agent-wechat/shared";
import { HubAvatar } from "../avatars.tsx";
import type { Connection } from "../connection.ts";
import { useConversationNavigation } from "../conversation-navigation.tsx";
import { ConversationItem } from "../conversation-scroll.tsx";
import { emojiText } from "../emoji-text.ts";
import { t } from "../i18n.ts";
import type { messagePresentation } from "../message-presentation.ts";
import { pause } from "../session.ts";
import { ForwardRecordCard, NativeMediaBubble, RecalledSnapshotBox, WcdbDiffBadge, WcdbLegendBar, wcdbDiffClassName } from "../wcdb-diff-helpers.tsx";
import type { TimestampFormat, WcdbThreadOverlay } from "./wcdb-chat-overlay.ts";

export function TimelineLegend({ overlay }: { overlay: WcdbThreadOverlay }) {
  return overlay.hasWcdbHighlights && <WcdbLegendBar />;
}

export type AgentMessageProps = {
  message: NativeMessage;
  connection: Connection;
  name: (id: string) => string;
  overlay?: WcdbMessageOverlay;
};

type WcdbMessageOverlay = {
  diff?: MessageSyncDiff;
  recalledSnapshot?: RecalledSnapshot;
  wcdbSticker?: StickerOverlay;
  wcdbForward?: ForwardRecord;
};

export function Timeline({ overlay, connection, accountId, ownUsername, name, Message, MessageDate }: {
  overlay: WcdbThreadOverlay;
  connection: Connection;
  accountId: string;
  ownUsername?: string | null;
  name: (id: string) => string;
  Message: ComponentType<AgentMessageProps>;
  MessageDate: ComponentType<{ value: string | null }>;
}) {
  const { mergedTimeline, diffByServerId, snapshotByServerId, stickersByServerId, forwardsByServerId } = overlay;
  const { date } = overlay.timestamps;
  return mergedTimeline.map((entry, index) => {
    const nextEntry = mergedTimeline[index + 1];
    const showNextDate =
      nextEntry &&
      date(entry.createdAt).toDateString() !==
        date(nextEntry.createdAt).toDateString();
    if (entry.kind === "agent") {
      const m = entry.message;
      return (
        <ConversationItem key={m.id} messageId={m.id}>
          <Message
            message={m}
            connection={connection}
            name={name}
            overlay={m.serverId ? {
              diff: diffByServerId.get(m.serverId),
              recalledSnapshot: snapshotByServerId.get(m.serverId),
              wcdbSticker: stickersByServerId[m.serverId],
              wcdbForward: forwardsByServerId[m.serverId],
            } : undefined}
          />
          {showNextDate && (
            <MessageDate value={nextEntry.createdAt} />
          )}
        </ConversationItem>
      );
    }
    const nm = entry.message;
    const id = `wcdb:${nm.threadId}:${nm.serverId}`;
    return (
      <ConversationItem
        key={id}
        messageId={id}
      >
        <NativeOnlyMessage
          message={nm}
          connection={connection}
          accountId={accountId}
          ownUsername={ownUsername}
          name={name}
          diff={diffByServerId.get(nm.serverId)}
          recalledSnapshot={snapshotByServerId.get(nm.serverId)}
          timestamps={overlay.timestamps}
        />
        {showNextDate && (
          <MessageDate value={nextEntry.createdAt} />
        )}
      </ConversationItem>
    );
  });
}

function NativeStickerImage({
  connection,
  accountId,
  messageId,
  threadId,
  serverId,
  cdnUrl,
  thumbUrl,
  width,
  height,
}: {
  connection: Connection;
  accountId: string;
  messageId?: string;
  threadId?: string | null;
  serverId?: string | null;
  cdnUrl?: string | null;
  thumbUrl?: string | null;
  width?: number | null;
  height?: number | null;
}) {
  const candidates = useMemo(
    () => [cdnUrl, thumbUrl].filter((u): u is string => !!u && u.length > 0),
    [cdnUrl, thumbUrl],
  );
  const [src, setSrc] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  const [retryTick, setRetryTick] = useState(0);
  useEffect(() => {
    if (candidates.length === 0 && !messageId && !serverId) {
      setFailed(true);
      return;
    }
    const controller = new AbortController();
    let objectUrl: string | null = null;
    setFailed(false);
    setSrc(null);
    void (async () => {
      for (let attempt = 0; attempt < 2; attempt++) {
        if (attempt > 0) {
          try {
            await pause(600, controller.signal);
          } catch {
            return;
          }
          if (controller.signal.aborted) return;
        }
        if (serverId) {
          try {
            const blob = await connection.chatlog.fetchWcdbStickerBlob(
              accountId,
              cdnUrl ?? "",
              controller.signal,
              { threadId, serverId },
            );
            if (controller.signal.aborted) return;
            objectUrl = URL.createObjectURL(blob);
            setSrc(objectUrl);
            return;
          } catch {
            if (controller.signal.aborted) return;
          }
        }
        for (const candidate of candidates) {
          try {
            const blob = await connection.chatlog.fetchWcdbStickerBlob(
              accountId,
              candidate,
              controller.signal,
              { threadId, serverId },
            );
            if (controller.signal.aborted) return;
            objectUrl = URL.createObjectURL(blob);
            setSrc(objectUrl);
            return;
          } catch {
            if (controller.signal.aborted) return;
          }
        }
        if (messageId) {
          try {
            const blob = await connection.chatlog.fetchMessageStickerFallbackBlob(
              accountId,
              messageId,
              controller.signal,
            );
            if (controller.signal.aborted) return;
            objectUrl = URL.createObjectURL(blob);
            setSrc(objectUrl);
            return;
          } catch {
            if (controller.signal.aborted) return;
          }
        }
      }
      if (!controller.signal.aborted) setFailed(true);
    })();
    return () => {
      controller.abort();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
    };
  }, [connection, accountId, messageId, threadId, serverId, cdnUrl, candidates, retryTick]);
  if (src) {
    return (
      <img
        className="wcdb-native-sticker"
        src={src}
        alt="动画表情"
        width={width ?? undefined}
        height={height ?? undefined}
        loading="lazy"
      />
    );
  }
  if (failed) {
    return (
      <p
        onClick={() => setRetryTick((n) => n + 1)}
        title="点击重试加载表情"
        style={{ cursor: "pointer" }}
      >
        [动画表情]
      </p>
    );
  }
  return <p>[正在加载表情…]</p>;
}
function NativeOnlyMessage({
  message: nm,
  connection,
  accountId,
  ownUsername,
  name,
  diff,
  recalledSnapshot,
  timestamps: { date, time },
}: {
  message: NativeWcdbMessage;
  connection: Connection;
  accountId: string;
  ownUsername?: string | null;
  name: (id: string) => string;
  diff?: MessageSyncDiff;
  recalledSnapshot?: RecalledSnapshot;
  timestamps: TimestampFormat;
}) {
  const navigation = useConversationNavigation();
  const id = `wcdb:${nm.threadId}:${nm.serverId}`;
  const own = !!ownUsername && !!nm.senderId && nm.senderId === ownUsername;
  const sender = own
    ? t("main.you")
    : nm.senderId
      ? name(nm.senderId)
      : name(nm.threadId);
  const ts = String(nm.createdAt);
  const isRecalled = nm.isRecalled || !!recalledSnapshot || diff?.nativeRecalled === true;
  const diffClass = wcdbDiffClassName("native_only", isRecalled);
  const effectiveDiff: MessageSyncDiff = diff ?? {
    threadId: nm.threadId,
    serverId: nm.serverId,
    kind: "native_only",
    reason: "present_in_native_wcdb_only",
    nativeRecalled: nm.isRecalled,
    agentRecalled: false,
    updatedAt: nm.syncedAt,
  };
  const hasSticker = nm.type === 47;
  return (
    <article
      className={`message ${own ? "own" : ""} ${diffClass}${
        navigation?.target?.id === id ? " quote-target" : ""
      }`}
      data-message-id={id}
    >
      <HubAvatar
        connection={connection}
        account={accountId}
        username={nm.senderId || (!own ? nm.threadId : null)}
        name={sender}
      />
      <div className="message-body">
        <div className="message-meta">
          {!own && <b>{sender}</b>}
          <WcdbDiffBadge diff={effectiveDiff} recalled={isRecalled} />
        </div>
        <div className="message-line">
          <div className="message-content">
            <div className={`bubble${isRecalled ? " recalled" : ""}`}>
              {hasSticker ? (
                <NativeStickerImage
                  connection={connection}
                  accountId={accountId}
                  threadId={nm.threadId}
                  serverId={nm.serverId}
                  cdnUrl={nm.stickerCdnUrl}
                  thumbUrl={nm.stickerThumbUrl}
                  width={nm.stickerWidth}
                  height={nm.stickerHeight}
                />
              ) : nm.forwardRecord ? (
                <ForwardRecordCard
                  record={nm.forwardRecord}
                  connection={connection}
                  accountId={accountId}
                  threadId={nm.threadId}
                  serverId={nm.serverId}
                />
              ) : nm.media ? (
                <NativeMediaBubble
                  connection={connection}
                  accountId={accountId}
                  threadId={nm.threadId}
                  serverId={nm.serverId}
                  media={nm.media}
                  fallbackBody={nm.body}
                />
              ) : (
                <p style={{ whiteSpace: "pre-wrap" }}>
                  {emojiText(nm.body || "[原生微信非文本消息]")}
                </p>
              )}
              {isRecalled && <RecalledSnapshotBox snapshot={recalledSnapshot} />}
            </div>
          </div>
          <time className="message-time" dateTime={date(ts).toISOString()}>
            {time(ts)}
          </time>
        </div>
      </div>
    </article>
  );
}

export function wcdbMessageSlots(
  m: NativeMessage,
  connection: Connection,
  presentation: ReturnType<typeof messagePresentation>,
  { diff, recalledSnapshot, wcdbSticker, wcdbForward }: WcdbMessageOverlay = {},
) {
  const isRecalled =
    presentation === "recalled" ||
    !!recalledSnapshot ||
    diff?.nativeRecalled === true ||
    diff?.agentRecalled === true;
  const diffClass = wcdbDiffClassName(diff?.kind, isRecalled);
  const recalledFallbackBody =
    !recalledSnapshot?.originalBody && isRecalled
      ? diff?.agentRecalled && !diff?.nativeRecalled
        ? diff?.nativeBody
        : diff?.nativeRecalled && !diff?.agentRecalled
          ? diff?.agentBody
          : null
      : null;
  const showBadge =
    isRecalled ||
    diff?.kind === "native_only" ||
    diff?.kind === "agent_only";

  return {
    diffClass, showBadge,
    badge: <WcdbDiffBadge diff={diff} recalled={isRecalled} />,
    snapshot: <RecalledSnapshotBox snapshot={recalledSnapshot} fallbackBody={recalledFallbackBody} />,
    forward: (presentation === "forwarded" ||
      (m.type === 49 && (m.appMessageType === 19 || m.appMessageType === 24))) && wcdbForward ? (
      <div className="bubble forwarded-message">
        <ForwardRecordCard
          record={wcdbForward}
          connection={connection}
          accountId={m.accountId}
          threadId={m.threadId}
          serverId={m.serverId ?? undefined}
        />
      </div>
    ) : null,
    sticker: m.type === 47 || (m.type === 49 && m.appMessageType === 8) ? (
      <NativeStickerImage
        connection={connection}
        accountId={m.accountId}
        messageId={m.id}
        threadId={m.threadId}
        serverId={m.serverId}
        cdnUrl={wcdbSticker?.cdnUrl}
        thumbUrl={wcdbSticker?.thumbUrl}
        width={wcdbSticker?.width}
        height={wcdbSticker?.height}
      />
    ) : undefined,
  };
}

export function RecalledBubble({ text, snapshot }: { text: string; snapshot: ReactNode }) {
  return <div className="bubble recalled"><div>{text}</div>{snapshot}</div>;
}
