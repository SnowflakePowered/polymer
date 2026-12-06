import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import type { CredentialSummary } from "@polymer-fe/frontend";
import { css } from "../../../styled-system/css";
import { Screen, ScreenHeader, Section, SettingRow, Button, ActionGroup, EmptyState, Icon } from "../../ui";
import { AppSidebar } from "../../components/AppSidebar";
import { useShell } from "../../app/shell-context";

const shellLayout = css({ display: "flex", height: "100%", color: "text", bg: "surface" });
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
  const credentials = window.Polymer.credentials;
  const [accounts, setAccounts] = createSignal(credentials.list());
  const [busy, setBusy] = createSignal<string | null>(null);
  const refresh = () => setAccounts(credentials.list());
  onMount(() => {
    credentials.addEventListener("change", refresh);
    onCleanup(() => credentials.removeEventListener("change", refresh));
  });
  const run = (id: string, action: (id: string) => Promise<void>) => {
    setBusy(id);
    void action(id)
      .catch(error => {
        const message = error instanceof Error ? error.message : String(error);
        if (!message.includes("closed before logging in")) shell.setModel("error", message);
      })
      .finally(() => { setBusy(null); refresh(); });
  };
  return <div class={shellLayout}><AppSidebar /><Screen class={screen} hints={[{ action: "back", label: "Back" }, { action: "activate", label: "OK" }]} onAction={action => { if (action.type !== "back") return false; shell.navigate("/"); return true; }}>
    <ScreenHeader title="Accounts" description="Sign in to services that plugins use." icon={<Icon name="user" class={headerIcon} strokeWidth={1.4} />} />
    <div class={content}>
      <For each={accounts()} fallback={<EmptyState title="No accounts" description="None of your plugins use an online account." />}>{account =>
        <Section title={account.display}>
          <SettingRow description={status(account)}>
            <ActionGroup>
              <Show when={account.status !== "active"}>
                <Button appearance="primary" pending={busy() === account.id} disabled={busy() !== null} onClick={() => run(account.id, id => credentials.login(id))}>Sign in</Button>
              </Show>
              <Show when={account.status !== "signedOut"}>
                <Button disabled={busy() !== null} onClick={() => run(account.id, id => credentials.logout(id))}>Sign out</Button>
              </Show>
            </ActionGroup>
          </SettingRow>
        </Section>}</For>
    </div>
  </Screen></div>;
}
