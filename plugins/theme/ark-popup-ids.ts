export const arkPopupIds = {
  name: "ark-popup-ids",
  enforce: "pre",
  transform(code: string, id: string) {
    if (!id.includes("/@ark-ui/solid/dist/") || !code.includes("const parentId = usePopupParentContext();")) return;
    return code
      .replaceAll("<PopupParentProvider value={", "<PopupParentProvider value={() => ")
      .replace("    parentId,", "    parentId: parentId?.(),")
      .replace(/^    id: service\.scope\.id$/m, "    get id() { return service.scope.id; }");
  },
} as const;
