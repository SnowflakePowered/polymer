import { createEffect, onSettled, type ParentProps } from "solid-js";
import { CategoryNavigation, useInputScope, useNavigation, type NavigationItem } from "../../ui";
import "./SettingsLayout.css";

export function SettingsLayout(props: ParentProps<{
  label: string;
  value: string;
  items: readonly NavigationItem[];
  onValueChange(value: string): void;
  autoFocus?: boolean;
  onDown?(): void;
}>) {
  let categories!: HTMLElement, panel!: HTMLElement;
  const navigation = useNavigation();
  const current = () => categories.querySelector<HTMLElement>('[aria-current="true"]');
  onSettled(() => { if (props.autoFocus) queueMicrotask(() => current()?.focus()); });
  createEffect(() => props.value, () => { panel.scrollTop = 0; }, { defer: true });
  useInputScope(() => ({ root: panel, handle: action => {
    if (action.type !== "move" || !action.direction) return false;
    const group = document.activeElement?.closest<HTMLElement>("[data-nav-group]");
    if (action.direction === "left" || action.direction === "right") {
      if (group && navigation.move(group, action.direction)) return true;
      if (action.direction === "left") current()?.focus();
      else navigation.bump(action.direction);
      return true;
    }
    if (navigation.move(panel, action.direction)) return true;
    if (action.direction === "down" && props.onDown) props.onDown();
    else navigation.bump(action.direction);
    return true;
  } }));

  return <div class="horizon-settings-section">
    <aside ref={categories} class="horizon-settings-categories">
      <CategoryNavigation label={props.label} value={props.value} items={props.items} onValueChange={props.onValueChange}
        onEnter={() => {
          const items = navigation.items(panel);
          const first = items.find(item => item.hasAttribute("data-input-default")) ?? items[0];
          if (!first) return navigation.bump("right");
          panel.scrollTop = 0;
          first.focus();
        }} />
    </aside>
    <section ref={panel} class="horizon-settings-panel" aria-label={props.items.find(item => item.value === props.value)?.label}>
      {props.children}
    </section>
  </div>;
}
