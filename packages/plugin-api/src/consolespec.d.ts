export type MachineSpec = import("@polymer-fe/types").MachineSpec;

/** The machine with consolespec ID `id`, such as `NINTENDO_SNES`, or `null` when it is unknown. */
export const machine: (id: string) => MachineSpec | null;

/** Every machine consolespec knows. */
export const machines: () => readonly MachineSpec[];
