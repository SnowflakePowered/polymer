export const resources = globalThis.__polymerResources;

export async function importFiles(source) {
  const files = new Map();
  async function visit(directory, prefix) {
    for await (const [name, entry] of directory) {
      if (name === ".git" || name === "__MACOSX") continue;
      if (entry.kind === "directory") await visit(entry, prefix + name + "/");
      else files.set(prefix + name, entry);
    }
  }
  await visit(source, "");
  return files;
}
