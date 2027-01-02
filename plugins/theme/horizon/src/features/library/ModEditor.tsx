import { For, Show, createSignal } from "solid-js";
import { createResource } from "@polymer-fe/solid/state";
import type { RecentGame } from "../../app/models";
import { ActionRow, Dialog, TextField } from "../../ui";

export function ModEditor(props: { game: RecentGame; onClose(): void }) {
  const library = window.Polymer.library;
  const mods = library.mods;
  const [name, setName] = createSignal(props.game.name);
  const [error, setError] = createSignal("");
  const [removing, setRemoving] = createSignal("");
  const [saving, setSaving] = createSignal(false);
  const [index, setIndex] = createSignal(0);
  type Setting = Awaited<ReturnType<typeof mods.list>>[number]["settings"][number];
  const [choices, setChoices] = createSignal<Record<string, Setting[]>>({});
  const revisions = new Map<string, string>();
  const [chains, setChains] = createSignal<string[][]>([]);
  const [bindings, setBindings] = createSignal<Awaited<ReturnType<typeof mods.stack.get>>>([]);
  const [data] = createResource(() => props.game.path, async path => {
    try {
      const entry = await library.launchables.find(path);
      if (!entry) throw new Error("Game is no longer in the library.");
      const id = entry.parentBinaryId ?? entry.binaryId;
      const game = await library.games.get(id);
      if (!game) throw new Error("Game is no longer in the library.");
      const discs = game.launchables.filter((d, i, all) => all.findIndex(x => x.binaryId === d.binaryId) === i)
        .sort((a, b) => Number(!!a.parentBinaryId) - Number(!!b.parentBinaryId));
      const variants = await Promise.all(discs.map(d => mods.variant(d.binaryId)));
      const [all, stack, codes] = await Promise.all([mods.list(), mods.stack.get(id), mods.codes.list(id)]);
      const items = all.filter(m => !m.platforms || m.platforms.includes(game.platform));
      const summary = await mods.summary(id);
      setChoices(Object.fromEntries(items.map(item => {
        const current = variants[0]?.options[item.id] as { choices?: Setting[] } | undefined;
        return [item.id, item.settings.map((option, i) => ({ ...option, choice: current?.choices?.[i]?.choice ?? option.choice }))];
      })));
      setChains(variants.map(v => [...(v?.steps ?? [])]));
      setBindings(stack);
      const compatible = await Promise.all(discs.map(async (disc, i) => new Set(await mods.compatible(variants[i]?.base ?? disc.id))));
      return { id, discs, variants, items, codes, compatible, summary };
    } catch (e) { setError(String(e)); }
  });
  const selected = () => chains()[index()] ?? [];
  const change = (ids: string[]) => setChains(old => old.map((chain, i) => i === index() ? ids : chain));
  const hasEntrypoint = () => data()?.items.some(m => m.entrypoint && selected().includes(m.id));
  const available = (m: Awaited<ReturnType<typeof mods.list>>[number]) =>
    m.format.startsWith("patch.") ? m.sourceCrc32 == null || selected().length > 0 || data()?.compatible[index()]?.has(m.id)
      : (!m.entrypoint || !hasEntrypoint()) && data()?.compatible[0]?.has(m.id);
  function promote<T>(list: readonly T[], index: number) {
    const result = [...list];
    if (index > 0) [result[index - 1], result[index]] = [result[index], result[index - 1]];
    return result;
  }
  const save = async (stack: boolean) => {
    const state = data();
    if (!state || saving()) return;
    setSaving(true);
    try {
      if (stack) await mods.stack.set(state.id, bindings());
      else {
        const discs = state.discs.map((disc, i) => {
          const variant = state.variants[i];
          if (variant && !variant.base) throw new Error("Restore the base game first.");
          const options = Object.fromEntries(chains()[i].map(id => [id, choices()[id]?.length ? { choices: choices()[id].map(({choices, ...option}) => option) } : variant?.options[id] ?? {}]));
          return { base: variant?.base ?? disc.id, steps: chains()[i], options };
        });
        const selectedRevisions = Object.fromEntries([...revisions].filter(([id]) => discs.some(d => d.steps.includes(id))));
        if (state.variants[0]) await mods.update(state.id, name(), discs, selectedRevisions);
        else await mods.create(name(), discs, selectedRevisions);
      }
      props.onClose();
    } catch (e) { setError(String(e)); }
    finally { setSaving(false); }
  };
  return <Dialog open title="Mods and patches" description={props.game.name} onOpenChange={open => { if (!open) props.onClose(); }}>
    <Show when={error()}><p role="alert">{error()}</p></Show>
    <Show when={data()}>
      <For each={data()?.summary}>{s => <p>{s.format} · {s.files} files · {s.overrides} overridden</p>}</For>
      <TextField label="Variant name" value={name()} onValueChange={setName} />
      <Show when={(data()?.discs.length ?? 0) > 1}>
        <For each={data()?.discs}>{(_, i) => <ActionRow onClick={() => setIndex(i())}>Disc {i() + 1}{index() === i() ? " · Selected" : ""}</ActionRow>}</For>
      </Show>
      <For each={selected()}>{(id, i) => <>
        <ActionRow description="Remove from chain" onClick={() => change(selected().filter((_, n) => n !== i()))}>
          {i() + 1}. {data()?.items.find(m => m.id === id)?.name}
        </ActionRow>
        <Show when={i() > 0}><ActionRow onClick={() => change(promote(selected(), i()))}>Move earlier</ActionRow></Show>
        <For each={choices()[id]}>{(option, position) =>
          <ActionRow description={option.choices[option.choice - 1] ?? "Disabled"} onClick={() => setChoices(old => ({
            ...old, [id]: old[id].map((setting, n) => n === position() ? { ...setting, choice: (setting.choice + 1) % (setting.choices.length + 1) } : setting),
          }))}>{option["section-name"]} · {option["option-name"]}</ActionRow>
        }</For>
      </>}</For>
      <For each={data()?.items.filter(m => available(m) && !selected().includes(m.id) && m.stack !== "codes" && (!index() || m.format.startsWith("patch.")))} fallback={<p>Import patch files or mod folders to add them to the chain.</p>}>{m => <>
        <ActionRow description={[m.format, m.title, m.digest.slice(0, 8)].filter(Boolean).join(" · ")} onClick={() => change([...selected(), m.id])}>Add {m.name}</ActionRow>
        <For each={data()?.items.filter(prev => prev.format === m.format && selected().includes(prev.id))}>{prev =>
          <ActionRow description="Keep the existing save lineage" onClick={() => {
            const original = revisions.get(prev.id) ?? prev.id;
            if (original === m.id) revisions.delete(m.id);
            else revisions.set(m.id, original);
            change(selected().map(id => id === prev.id ? m.id : id));
          }}>Use as an update to {prev.name}</ActionRow>
        }</For>
      </>}</For>
      <ActionRow disabled={!chains()[0]?.length || saving() || !name().trim()} onClick={() => void save(false)}>
        {data()?.variants[0] ? "Update variant" : "Create variant"}
      </ActionRow>
      <For each={bindings()}>{(binding, i) => <>
        <ActionRow description={binding.enabled ? "Disable" : "Enable"} onClick={() => setBindings(old => old.map((b, n) => n === i() ? { ...b, enabled: !b.enabled } : b))}>
          {i() + 1}. {data()?.items.find(m => m.id === binding.modId)?.name}
        </ActionRow>
        <Show when={i() > 0}><ActionRow onClick={() => setBindings(old => promote(old, i()))}>Move earlier</ActionRow></Show>
      </>}</For>
      <For each={data()?.items.filter(m => available(m) && !m.format.startsWith("patch.") && !m.requiresVariant)}>{m =>
        <ActionRow description={bindings().some(b => b.modId === m.id) ? "Bound · Remove" : "Bind without creating a variant"}
          onClick={() => setBindings(old => old.some(b => b.modId === m.id) ? old.filter(b => b.modId !== m.id) : [...old, { modId: m.id, enabled: true }])}>{m.name}</ActionRow>
      }</For>
      <Show when={data()?.items.some(m => !m.format.startsWith("patch."))}>
        <ActionRow disabled={saving()} onClick={() => void save(true)}>Save optional packs</ActionRow>
      </Show>
      <For each={data()?.items.filter(m => !available(m) && m.format.startsWith("patch."))}>{m =>
        <ActionRow disabled description="The source size or checksum differs from this disc.">{m.name}</ActionRow>
      }</For>
      <For each={data()?.items.filter(m => available(m) && !selected().includes(m.id) && !bindings().some(b => b.modId === m.id))}>{m =>
        <ActionRow description={removing() === m.id ? "Select again to confirm deletion from the library" : "Remove from library"} onClick={async () => {
          if (removing() !== m.id) { setRemoving(m.id); return; }
          try { await mods.remove(m.id); props.onClose(); } catch (e) { setError(String(e)); }
        }}>{m.name}</ActionRow>
      }</For>
      <For each={data()?.codes}>{code => <ActionRow description={code.enabled ? "Disable" : "Enable"} onClick={async () => {
        try { await mods.codes.toggle(data()!.id, code.format, code.sourceId, code.id, !code.enabled, code.value); props.onClose(); }
        catch (e) { setError(String(e)); }
      }}>{code.name}</ActionRow>}</For>
    </Show>
  </Dialog>;
}
