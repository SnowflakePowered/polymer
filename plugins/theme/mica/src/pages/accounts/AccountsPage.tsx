import { For, Show } from "solid-js";
import { useCredentials, useUserInfoProviders } from "@polymer-fe/solid/settings";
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
  const { accounts, busy, login, logout } = useCredentials(shell.fail);
  const profiles = useUserInfoProviders(shell.fail);
  return <Page class="mc-accounts" focusWhen={() => accounts().length} hints={[{ action: "activate", label: "Select" }, { action: "back", label: "Back" }]} onAction={action => {
    if (action.type !== "back") return false;
    shell.navigate("/");
    return true;
  }}>
    <div class="mc-accounts-body">
      <h1 class="mc-accounts-title">Accounts</h1>
      <For each={accounts()} fallback={<EmptyState title="No accounts" body="None of your plugins use an online account." />}>{account =>
        <Field label={account.display} description={status(account)} icon={<Icon name="user" color="#9aa0a8" />}>
          <Show when={account.status !== "active"}>
            <Button primary disabled={busy() !== null} onClick={() => login(account.id)}>Sign in</Button>
          </Show>
          <Show when={profiles.provides(account.id)}>
            <Button disabled={profiles.shown(account.id)} onClick={() => profiles.choose(account.id)}>{profiles.shown(account.id) ? "Shown on profile" : "Show on profile"}</Button>
          </Show>
          <Show when={account.status !== "signedOut"}>
            <Button disabled={busy() !== null} onClick={() => logout(account.id)}>Sign out</Button>
          </Show>
        </Field>}</For>
    </div>
  </Page>;
}
