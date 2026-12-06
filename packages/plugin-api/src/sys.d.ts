/** Operating system and architecture of the Polymer host. */
export const osIdentifier: string;

/** Graphics APIs this machine runs and Polymer captures, in preference order. */
export const graphicsApis: readonly import("polymer:api").GraphicsHook[];

/** The Polymer process ID. */
export const pid: number;
