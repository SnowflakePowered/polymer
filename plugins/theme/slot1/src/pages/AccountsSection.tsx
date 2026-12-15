import { For, Show } from "solid-js";
import { useCredentials } from "@polymer-fe/solid/settings";
import type { CredentialSummary } from "@polymer-fe/frontend";
import { useShell } from "../app/shell";
import { ActionButton, Row } from "../ui/controls";

const status = (account: CredentialSummary) => ({
  active: `Signed in as ${account.username}`,
  expired: `Sign-in for ${account.username} expired`,
  signedOut: "Not signed in",
})[account.status];

export function AccountsSection() {
  const shell = useShell();
  const { accounts, busy, login, logout } = useCredentials(shell.fail);
  return <For each={accounts()} fallback={<Row icon="account" label="None of your plugins use an online account." />}>{account =>
    <Row icon="account" caption={status(account)} label={account.display}>
      <Show when={account.status !== "active"}><ActionButton tone="cyan" label={busy() === account.id ? "Signing in…" : "Sign in"} focusable onClick={() => { if (!busy()) login(account.id); }} /></Show>
      <Show when={account.status !== "signedOut"}><ActionButton tone="red" label="Sign out" focusable onClick={() => { if (!busy()) logout(account.id); }} /></Show>
    </Row>}</For>;
}
