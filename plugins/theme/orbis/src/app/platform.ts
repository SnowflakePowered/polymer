export { android as ANDROID } from "@polymer-fe/frontend/platform";

export const focusTarget: EventTarget = window.Polymer.android ?? window;
