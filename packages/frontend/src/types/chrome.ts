/** `#rrggbb` or `#rrggbbaa`. */
export type ChromeColor = string;

export type ChromeText = Readonly<{
  /** A font file URL, resolved against the shell document. */
  font?: string;
  size?: number;
  color?: ChromeColor;
  uppercase?: boolean;
}>;

export type ChromeButton = Readonly<{
  fill?: ChromeColor;
  text?: ChromeColor;
  stroke?: ChromeColor;
  focusFill?: ChromeColor;
  focusText?: ChromeColor;
}>;

/** The look of host-drawn prompts and the loading card. Unset fields keep the host's Fluent defaults. */
export type ChromeStyle = Readonly<{
  scrim?: ChromeColor;
  surface?: ChromeColor;
  /** Defaults to `surface` when only that is given. */
  footer?: ChromeColor;
  border?: ChromeColor;
  borderWidth?: number;
  /** Defaults to `border`. */
  divider?: ChromeColor;
  shadow?: ChromeColor;
  rounding?: number;
  padding?: number;
  /** The widest the dialog grows, in CSS pixels; it narrows to fit the window. */
  width?: number;
  /** `uppercase` here also applies to choice names and button labels. */
  title?: ChromeText;
  body?: ChromeText;
  /** Aligns the title and message. */
  align?: "start" | "center";
  titleUnderline?: boolean;
  accent?: ChromeColor;
  selection?: ChromeColor;
  selectionText?: ChromeColor;
  /** The cancel button. */
  button?: ChromeButton;
  /** The confirm button. */
  primary?: ChromeButton;
  focusRing?: ChromeColor;
  buttonRounding?: number;
  /** `bar` spans the footer with flat buttons split by a divider. */
  buttons?: "inset" | "bar";
  buttonOrder?: "confirm-first" | "cancel-first";
}>;

export interface ChromeApi {
  /** Restyles host-drawn prompts (account access, theme picker, loading). Lasts until the shell reloads into another theme. */
  setStyle(style: ChromeStyle): Promise<void>;
}
