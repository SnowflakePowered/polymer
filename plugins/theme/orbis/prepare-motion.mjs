import { readFile, writeFile } from "node:fs/promises";

const engine = new URL("./node_modules/solid-motion/dist/engine.js", import.meta.url);
const source = await readFile(engine, "utf8");
const create = "const value = motionValue(readBaseValue(ctx.element, key));";
const dispose = "ctx.values.clear();";
if (!source.includes(create) || !source.includes(dispose)) throw new Error("Unexpected solid-motion engine version");

const adapted = source.replace(create, `
        const initial = readBaseValue(ctx.element, key);
        const native = ctx.element instanceof HTMLElement &&
            !ctx.element.hasAttribute("data-projected") && (key === "opacity" || key === "transform");
        if (native && !ctx.owner) {
            ctx.owner = new HTMLVisualElement({
                props: {}, presenceContext: null,
                visualState: { latestValues: {}, renderState: { transform: {}, transformOrigin: {}, style: {}, vars: {} } },
            });
            ctx.owner.mount(ctx.element);
        }
        const value = motionValue(initial, native ? { owner: ctx.owner } : undefined);`)
    .replace(dispose, `${dispose} ctx.owner?.unmount();`);
await writeFile(engine, 'import { HTMLVisualElement } from "motion-dom";\n' + adapted);
