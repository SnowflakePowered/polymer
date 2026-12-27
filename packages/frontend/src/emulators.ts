/** The name an emulator plugin gives itself, or its id when the plugin is no longer installed or none is chosen. */
export const emulatorName = (id: string) => id && (window.Polymer.plugin.list().find(plugin => plugin.id === id)?.name ?? id);
