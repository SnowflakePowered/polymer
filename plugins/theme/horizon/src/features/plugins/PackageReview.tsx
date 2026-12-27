import { For, Show } from "solid-js";
import { Button, Dialog, ListRow } from "../../ui";
import type { Review } from "./packages";

const permissionLabels = {
  network: "Connect to host", insecureNetwork: "Connect without verifying certificates",
  pipe: "Access local pipe", credential: "Read saved login", login: "Sign in to website", keyServer: "Receive secrets from server",
};

export function PackageReview(props: { review: Review; close(): void }) {
  let cancel!: HTMLButtonElement;
  return <Dialog open class="horizon-package-review" title={props.review.title} initialFocus={() => cancel}
    onOpenChange={open => { if (!open) props.close(); }} actions={<>
      <Button ref={cancel} onClick={props.close}>Cancel</Button>
      <Button appearance={props.review.danger ? "danger" : "primary"} onClick={() => {
        const review = props.review;
        props.close();
        review.accept();
      }}>{props.review.action}</Button>
    </>}>
    <p>{props.review.message}</p>
    <Show when={props.review.permissions?.length}>
      <h3>Requested permissions</h3>
      <For each={props.review.permissions}>{permission =>
        <ListRow focusable label={permissionLabels[permission.kind]} description={permission.value} />
      }</For>
    </Show>
  </Dialog>;
}
