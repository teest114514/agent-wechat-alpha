import { useState, type ComponentType, type ReactNode } from "react";
import { AccountKeyStatus } from "../account-key-status.tsx";
import type { Connection } from "../connection.ts";
import { desktopInvoke } from "../desktop.ts";
import type { Account } from "../session.ts";
import { WeChatPreparation } from "../wechat-preparation.tsx";

type LoginProps = {
  connection: Connection;
  account: string;
  signedIn: () => Promise<void>;
  cancel: () => void;
  start: boolean;
};

export function LoginEntry({ Login, profile, signInRequired, ...props }: Omit<LoginProps, "account"> & {
  Login: ComponentType<LoginProps>;
  profile: Pick<Account, "id" | "ownUsername">;
  signInRequired: string | null;
}) {
  const { id: account, ownUsername } = profile;
  const { connection, start, cancel } = props;
  const freshAccount = !ownUsername?.trim() && signInRequired !== account;
  const [showPreparation, setShowPreparation] = useState(() =>
    start && freshAccount && connection.desktopLocal === true &&
    !connection.simulator && connection.hubVersion?.target?.endsWith("-apple-darwin") === true &&
    !connection.loginAttempt(account).hasPending(),
  );
  const [prepared, setPrepared] = useState<string | undefined>();
  return showPreparation ? (
    <WeChatPreparation
      account={account}
      cancel={cancel}
      proceed={(captured) => { setPrepared(captured); setShowPreparation(false); }}
    />
  ) : <Login {...props} account={account} signedIn={async () => {
    if (prepared) await desktopInvoke("desktop_apply_wechat_keys", { account, dataDir: prepared });
    await props.signedIn();
  }} />;
}

export function renderAccountChoice(connection: Connection, account: Account, row: ReactNode) {
  return (
    <div className="account-choice" key={account.id} data-account-id={account.id}>
      {row}
      <AccountKeyStatus connection={connection} account={account} />
    </div>
  );
}
