import { useState } from "react";
import { ChatlogAutomationPanel } from "../chatlog-automation-panel.tsx";
import type { Connection } from "../connection.ts";
import { desktop } from "../desktop.ts";
import { t } from "../i18n.ts";
import { MentionsPanel } from "../mentions-panel.tsx";
import { PerformanceMonitorDialog } from "../performance-monitor.tsx";
import { router } from "../router.ts";
import type { SessionState } from "../session.ts";
import { Button, Icon } from "../ui.tsx";
import { WcdbSyncPanel } from "../wcdb-sync-panel.tsx";

export function usePanels(setAccountMenu: (open: boolean) => void) {
  const [mentionsOpen, setMentionsOpen] = useState(false);
  const [wcdbOpen, setWcdbOpen] = useState(false);
  const [automationOpen, setAutomationOpen] = useState(false);
  const [performanceOpen, setPerformanceOpen] = useState(false);
  return {
    mentionsOpen, setMentionsOpen, wcdbOpen, setWcdbOpen,
    automationOpen, setAutomationOpen, performanceOpen, setPerformanceOpen, setAccountMenu,
  };
}

type AlphaPanels = ReturnType<typeof usePanels>;

export function RailSlots({ panels }: { panels: AlphaPanels }) {
  const { mentionsOpen, setMentionsOpen, wcdbOpen, setWcdbOpen, automationOpen, setAutomationOpen } = panels;
  return (
    <>
      <button
        className={`nav-btn ${mentionsOpen ? "active" : ""}`}
        aria-label={t("mentionHistory.title")}
        title={t("mentionHistory.title")}
        onClick={() => {
          setWcdbOpen(false);
          setAutomationOpen(false);
          setMentionsOpen((v) => !v);
        }}
      >
        <Icon name="mention" />
      </button>
      <button
        className={`nav-btn ${wcdbOpen ? "active" : ""}`}
        aria-label={t("wcdbSync.syncDialog")}
        title={t("wcdbSync.syncDialog")}
        onClick={() => {
          setMentionsOpen(false);
          setAutomationOpen(false);
          setWcdbOpen((v) => !v);
        }}
      >
        <Icon name="server" />
      </button>
      <button
        className={`nav-btn ${automationOpen ? "active" : ""}`}
        aria-label={t("automation.title")}
        title={t("automation.title")}
        onClick={() => {
          setMentionsOpen(false);
          setWcdbOpen(false);
          setAutomationOpen((v) => !v);
        }}
      >
        <Icon name="send" />
      </button>
    </>
  );
}

export function PerformanceRailSlot({ panels }: { panels: AlphaPanels }) {
  const { performanceOpen, setPerformanceOpen, setMentionsOpen, setWcdbOpen, setAutomationOpen, setAccountMenu } = panels;
  return desktop && (
    <button
      className={`nav-btn ${performanceOpen ? "active" : ""}`}
      aria-label={t("performanceMonitor.title")}
      title={t("performanceMonitor.title")}
      aria-haspopup="dialog"
      aria-expanded={performanceOpen}
      onClick={() => {
        setMentionsOpen(false);
        setWcdbOpen(false);
        setAutomationOpen(false);
        setAccountMenu(false);
        setPerformanceOpen(true);
      }}
    >
      <Icon name="activity" />
    </button>
  );
}

export function SettingsSlot({ account, connection }: { account: string | null; connection: Connection }) {
  return account && <WcdbSyncPanel client={connection.chatlog} accountId={account} session={connection.session} />;
}

export function Overlays({ panels, connection, state, select, refreshWcdb }: {
  panels: AlphaPanels;
  connection: Connection;
  state: Pick<SessionState, "account" | "contacts" | "threads">;
  select: (threadId: string) => void;
  refreshWcdb: () => void;
}) {
  const { mentionsOpen, setMentionsOpen, wcdbOpen, setWcdbOpen, automationOpen, setAutomationOpen, performanceOpen, setPerformanceOpen } = panels;
  const session = connection.session;
  function closeWcdb() {
    setWcdbOpen(false);
    refreshWcdb();
  }
  return (
    <>
      {desktop && performanceOpen && (
        <PerformanceMonitorDialog close={() => setPerformanceOpen(false)} />
      )}
      {mentionsOpen && state.account && (
        <div className="overlay-backdrop" onClick={() => setMentionsOpen(false)}>
          <section
            className="modal settings-modal automation-modal"
            role="dialog"
            aria-modal="true"
            aria-label={t("mentionHistory.title")}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h2>{t("mentionHistory.title")}</h2>
              <Button
                icon="close"
                label={t("contactsUi.close")}
                onClick={() => setMentionsOpen(false)}
              />
            </div>
            <div className="modal-body">
              <MentionsPanel
                key={state.account}
                contacts={state.contacts}
                threads={state.threads}
                client={connection.chatlog}
                accountId={state.account}
                onJumpToMessage={(threadId, messageId) => {
                  setMentionsOpen(false);
                  if (messageId) {
                    router.push({
                      name: "message",
                      server: connection.serverId,
                      account: state.account!,
                      thread: threadId,
                      message: messageId,
                    });
                  } else {
                    select(threadId);
                  }
                }}
              />
            </div>
          </section>
        </div>
      )}
      {wcdbOpen && state.account && (
        <div
          className="overlay-backdrop"
          onClick={closeWcdb}
        >
          <section
            className="modal settings-modal"
            role="dialog"
            aria-modal="true"
            aria-label={t("wcdbSync.syncDialog")}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h2>{t("wcdbSync.syncDialog")}</h2>
              <Button
                icon="close"
                label={t("contactsUi.close")}
                onClick={closeWcdb}
              />
            </div>
            <div className="modal-body">
              <WcdbSyncPanel
                client={connection.chatlog}
                accountId={state.account}
                session={session}
              />
            </div>
          </section>
        </div>
      )}
      {automationOpen && state.account && (
        <div
          className="overlay-backdrop"
          onClick={() => setAutomationOpen(false)}
        >
          <section
            className="modal settings-modal automation-modal"
            role="dialog"
            aria-modal="true"
            aria-label={t("automation.title")}
            onClick={(e) => e.stopPropagation()}
          >
            <div className="modal-head">
              <h2>{t("automation.title")}</h2>
              <Button
                icon="close"
                label={t("contactsUi.close")}
                onClick={() => setAutomationOpen(false)}
              />
            </div>
            <div className="modal-body">
              <ChatlogAutomationPanel
                key={state.account}
                connection={connection}
                client={connection.chatlog}
                accountId={state.account}
              />
            </div>
          </section>
        </div>
      )}
    </>
  );
}
