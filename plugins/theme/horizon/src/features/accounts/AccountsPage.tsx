import { For, Show } from "solid-js";
import { useCredentials, useUserInfoProviders } from "@polymer-fe/solid/settings";
import type { CredentialSummary } from "@polymer-fe/frontend";
import { css } from "../../../styled-system/css";
import { Screen, ScreenHeader, Section, SettingRow, Button, ActionGroup, EmptyState, Icon } from "../../ui";
import { useShell } from "../../app/shell-context";

const shellLayout = css({ display: "flex", minWidth: "0", flex: "1" });
const screen = css({ minWidth: "0", flex: "1" });
const headerIcon = css({ width: "2.4rem", height: "2.4rem", flex: "none" });
const content = css({ flex: "1", minHeight: "0", overflow: "auto", padding: "1.5rem .25rem" });

const status = (account: CredentialSummary) => ({
  active: `Signed in as ${account.username}.`,
  expired: `The sign-in for ${account.username} has expired. Sign in again to keep using it.`,
  signedOut: "Not signed in.",
})[account.status];

export function AccountsPage() {
  const shell = useShell();
  const failed = (error: unknown) => shell.setModel(state => { state.error = error instanceof Error ? error.message : String(error); });
  const { accounts, busy, login, logout } = useCredentials(failed);
  const profiles = useUserInfoProviders(failed);
  return <div class={shellLayout}><Screen class={screen} hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]} onAction={action => { if (action.type !== "back") return false; shell.leavePage(); return true; }}>
    <ScreenHeader title="Accounts" description="Sign in to services that plugins use." icon={<Icon name="user" class={headerIcon} strokeWidth={1.4} />} />
    <div class={content}>
      <For each={accounts()} fallback={<EmptyState title="No accounts" description="None of your plugins use an online account." />}>{account =>
        <Section title={account.display}>
          <SettingRow description={status(account)}>
            <ActionGroup>
              <Show when={account.status !== "active"}>
                <Button appearance="primary" pending={busy() === account.id} disabled={busy() !== null} onClick={() => login(account.id)}>Sign in</Button>
              </Show>
              <Show when={profiles.provides(account.id)}>
                <Button disabled={profiles.shown(account.id)} onClick={() => profiles.choose(account.id)}>{profiles.shown(account.id) ? "Shown on profile" : "Show on profile"}</Button>
              </Show>
              <Show when={account.status !== "signedOut"}>
                <Button disabled={busy() !== null} onClick={() => logout(account.id)}>Sign out</Button>
              </Show>
            </ActionGroup>
          </SettingRow>
        </Section>}</For>
    </div>
  </Screen></div>;
}
