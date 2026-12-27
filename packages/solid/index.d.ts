import type { HTMLTrackedSurfaceElement, HTMLTrackedSurfaceGroupElement } from "@polymer-fe/frontend";

declare module "@solidjs/web" {
  namespace JSX {
    interface IntrinsicElements {
      "tracked-surface": HTMLAttributes<HTMLTrackedSurfaceElement> & { src?: string };
      "tracked-surface-group": HTMLAttributes<HTMLTrackedSurfaceGroupElement>;
      "model-viewer": HTMLAttributes<HTMLElement> & {
        src?: string;
        "camera-orbit"?: string;
        "field-of-view"?: string;
        orientation?: string;
        "auto-rotate"?: string;
        "rotation-per-second"?: string;
      };
      "liquid-glass": HTMLAttributes<HTMLElement>;
    }
  }
}
