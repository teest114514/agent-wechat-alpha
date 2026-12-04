import { useCallback, useMemo, useRef, type RefObject } from "react";
import { flushSync } from "react-dom";
import type { NativeThread } from "@agent-wechat/shared";
import type { RequestSelection } from "../contact-requests.tsx";
import type { Connection } from "../connection.ts";
import { conversationCategory, type ConversationCategory } from "../conversation-filters.ts";
import { currentLanguage } from "../i18n.ts";
import { buildPeerCatalog, matchesPeerQuery, peerSearchFields } from "../peer-search.ts";
import { router } from "../router.ts";
import type { ViewRoute } from "../routes.ts";
import type { SessionState } from "../session.ts";
import { useThreadPinPreview } from "../thread-pinning.tsx";
import { orderThreads } from "../thread-preview.ts";

const EMPTY_THREADS: NativeThread[] = [];

export function useComposerFocus(mentionInput: RefObject<HTMLDivElement | null>, messageInput: RefObject<HTMLTextAreaElement | null>) {
  return useCallback(() => {
    (mentionInput.current ?? messageInput.current)?.focus({ preventScroll: true });
  }, [mentionInput, messageInput]);
}

export function useSidebarSelection(
  connection: Connection,
  account: string | null,
  view: ViewRoute["name"],
  setInChat: (query: string) => void,
  focusMessage: () => void,
  setRequestSelection: (selection: RequestSelection) => void,
) {
  const { session, serverId } = connection;
  const select = useCallback((id: string, mode: "push" | "replace" = "push", keepInfo = true) => {
    // Commit the selected composer within the click gesture, including on mobile.
    // History continues loading without delaying focus or stealing it later.
    flushSync(() => {
      setInChat("");
      void session.select(id);
      // The details panel stays open while switching conversations, as it did before routes.
      router[mode]({
        name: keepInfo && view === "info" ? "info" : "chat",
        server: serverId,
        account: account!,
        thread: id,
      });
    });
    focusMessage();
  }, [session, view, serverId, account, focusMessage, setInChat]);
  const showContactDetails = useCallback((contact: { id: string; displayName: string }) => {
    setRequestSelection({ contact });
  }, [setRequestSelection]);
  return { select, showContactDetails };
}

export function useSidebarLists(
  connection: Connection,
  state: Pick<SessionState, "account" | "contacts" | "threads">,
  section: "chats" | "contacts",
  categories: ConversationCategory[],
  query: string,
  name: (id: string) => string,
) {
  const chatListRef = useRef<HTMLDivElement | null>(null);
  const threadPreview = useThreadPinPreview(
    connection, state.account!, section === "chats" ? state.threads : EMPTY_THREADS,
  );
  const language = currentLanguage();
  const threads = useMemo(() => {
    if (section !== "chats") return [];
    const searchPeers = query.trim() ? new Map(
      buildPeerCatalog(state.contacts, state.threads).map((peer) => [peer.id, peer]),
    ) : null;
    return orderThreads(threadPreview).filter((thread) => {
      if (categories.length) {
        const category = conversationCategory(thread);
        if (!category || !categories.includes(category)) return false;
      }
      return !searchPeers ||
        matchesPeerQuery([name(thread.id), ...peerSearchFields(searchPeers.get(thread.id))], query);
    });
  }, [section, threadPreview, categories, name, query, language, state.contacts, state.threads]);
  const visibleContacts = useMemo(() => section === "contacts"
    ? state.contacts.filter((c) =>
        c.relation === "friend" &&
        matchesPeerQuery([c.displayName, c.remark, c.nickname, c.alias, c.username, c.id], query),
      )
    : [], [section, state.contacts, query]);
  return { chatListRef, threads, visibleContacts };
}

export { VirtualizedContactList as ContactList } from "../virtual-contact-list.tsx";
