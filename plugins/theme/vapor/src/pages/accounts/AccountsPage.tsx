import { For, Show, createSignal, onCleanup, onMount } from "solid-js";
import type { CredentialSummary } from "@polymer-fe/frontend";
import { useShell } from "../../app/shell";
import { Button, EmptyState, Field, Icon, Page } from "../../ui";
import "./accounts.css";

const status = (account: CredentialSummary) => ({
  active: `Signed in as ${account.username}`,
  expired: `The sign-in for ${account.username} has expired. Sign in again to keep using it.`,
  signedOut: "Not signed in",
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
      .catch(error => { if (!String(error instanceof Error ? error.message : error).includes("closed before logging in")) shell.fail(error); })
      .finally(() => { setBusy(null); refresh(); });
  };
  return <Page class="vp-accounts" focusWhen={() => accounts().length} hints={[{ action: "activate", label: "Select" }, { action: "back", label: "Back" }]} onAction={action => {
    if (action.type !== "back") return false;
    shell.navigate("/");
    return true;
  }}>
    <div class="vp-accounts-body">
      <h1 class="vp-accounts-title">Accounts</h1>
      <For each={accounts()} fallback={<EmptyState title="No accounts" body="None of your plugins use an online account." />}>{account =>
        <Field label={account.display} description={status(account)} icon={<Icon name="user" color="#8b929a" />}>
          <Show when={account.status !== "active"}>
            <Button primary disabled={busy() !== null} onClick={() => run(account.id, id => credentials.login(id))}>Sign in</Button>
          </Show>
          <Show when={account.status !== "signedOut"}>
            <Button disabled={busy() !== null} onClick={() => run(account.id, id => credentials.logout(id))}>Sign out</Button>
          </Show>
        </Field>}</For>
    </div>
  </Page>;
}
