import { createEffect, createStore, reconcile, createTrackedEffect, onCleanup, onSettled, untrack, type ParentProps } from "solid-js";
import { NotificationCenter, type Notification } from "@polymer-fe/frontend/notifications";
import { useShell } from "../../app/shell-context";
import { NotificationContext } from "./notification-context";

export function NotificationProvider(props: ParentProps) {
  const shell = useShell();
  const [items, setItems] = createStore<Record<string, Notification>>({});
  const notifications = new NotificationCenter(window.Polymer, next => setItems(reconcile(Object.fromEntries(next.map(item => [item.id, item])))));
  onCleanup(() => notifications.dispose());
  createTrackedEffect(() => {
    const activities = shell.model.libraryActivities.map(activity => ({ ...activity }));
    untrack(() => {
      for (const activity of activities) notifications.upsert({ ...activity, id: `library:${activity.id}` });
      if (!activities.some(item => item.id === "imports")) notifications.remove("library:imports");
    });
  });
  createTrackedEffect(() => {
    const message = shell.model.error;
    untrack(() => message ? notifications.upsert({ id: "error", title: "Something went wrong", message, state: "error" }) : notifications.remove("error"));
  });
  createTrackedEffect(() => {
    const toast = shell.model.controllerToast;
    const name = toast?.name, index = toast?.index;
    untrack(() => name !== undefined ? notifications.upsert({ id: "controller", title: name, message: `Connected as player ${index! + 1}`, state: "info" }) : notifications.remove("controller"));
  });
  createEffect(() => shell.model.launch, launch => launch ? notifications.watchLaunch(launch) : undefined);
  onSettled(() => notifications.start());
  return <NotificationContext value={{
    items: () => Object.values(items),
    dismiss: id => notifications.dismiss(id),
    reopen: id => notifications.reopen(id),
  }}>{props.children}</NotificationContext>;
}
