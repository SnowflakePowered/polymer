import type { HTMLTrackedSurfaceElement, HTMLTrackedSurfaceGroupElement } from "@polymer-fe/frontend";

declare module "solid-js" {
  namespace JSX {
    interface IntrinsicElements {
      "tracked-surface": HTMLAttributes<HTMLTrackedSurfaceElement> & { src?: string };
      "tracked-surface-group": HTMLAttributes<HTMLTrackedSurfaceGroupElement>;
      "model-viewer": HTMLAttributes<HTMLElement>;
      "liquid-glass": HTMLAttributes<HTMLElement>;
    }
    interface ExplicitAttributes {
      src: string;
      "camera-orbit": string;
      "field-of-view": string;
      orientation: string;
      "auto-rotate": string;
      "rotation-per-second": string;
      "label-src": string;
      "label-material": string;
      "label-fit": string;
    }
  }
}
