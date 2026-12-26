/** `#rrggbb` or `#rrggbbaa`. */
export type ChromeColor = string;

export type ChromeText = Readonly<{
  /** A font file URL, resolved against the shell document. */
  font?: string;
  size?: number;
  color?: ChromeColor;
  uppercase?: boolean;
}>;

/** Native Liquid Glass. Where the host cannot draw it, the solid colours are used instead. */
export type ChromeGlass = Readonly<{
  /** Defaults to `regular`. */
  style?: "regular" | "clear";
  /** Tints the glass. Unset leaves it untinted. */
  tint?: ChromeColor;
}>;

export type ChromeButton = Readonly<{
  fill?: ChromeColor;
  text?: ChromeColor;
  stroke?: ChromeColor;
  focusFill?: ChromeColor;
  focusText?: ChromeColor;
  /** A glossy highlight over the button. Unset leaves it flat. */
  gloss?: ChromeColor;
  /** Light around the edge of the focused button. */
  glow?: ChromeColor;
  /** Sets the label in the title font. */
  strong?: boolean;
  /** Draws the button as glass. `fill` is the fallback; `focusFill` is laid over the glass. */
  glass?: ChromeGlass;
}>;

/** The rows of a prompt that offers choices, such as the theme picker. */
export type ChromeChoice = Readonly<{
  /** Defaults to `buttonRounding`. */
  rounding?: number;
  /** An accent bar beside the selected row. Defaults to `true`. */
  marker?: boolean;
  /** The tile holding the row's initial. Defaults to `accent` at 35%. */
  badge?: ChromeColor;
  /** A row under the pointer. Defaults to `selection` at 60%. */
  hover?: ChromeColor;
  /** Light along the top and bottom of the selected row. */
  glow?: ChromeColor;
  /** Row height, in multiples of `body.size`. Defaults to 5.4. */
  height?: number;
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
  /** Draws the dialog as glass. `surface` and `footer` are the fallback. */
  glass?: ChromeGlass;
  choice?: ChromeChoice;
}>;

export interface ChromeApi {
  /** Restyles host-drawn prompts (account access, theme picker, loading). Lasts until the shell reloads into another theme. */
  setStyle(style: ChromeStyle): Promise<void>;
}
