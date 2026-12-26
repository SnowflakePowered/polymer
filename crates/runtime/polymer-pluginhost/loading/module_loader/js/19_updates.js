export function runtimeUpdates(runtime, id) {
  return {
    async *onCheckUpdates(query) {
      if (query.kind !== "contents") return;
      const source = await runtime.release(id);
      yield { kind: "contents", id, label: id, version: source.version, source };
    },
    async onFetchUpdate(candidate) {
      await runtime.update([candidate.source]);
    },
  };
}
