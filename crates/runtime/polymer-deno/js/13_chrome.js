import { op_chrome_set_style } from "ext:core/ops";

const NO_FONT = new Uint8Array();

export function createChrome() {
  const font = async (url) => {
    if (url === undefined || url === null) return NO_FONT;
    const response = await fetch(new URL(String(url), globalThis.location?.href));
    if (!response.ok) throw new TypeError(`could not load the chrome font ${url}: ${response.status}`);
    return new Uint8Array(await response.arrayBuffer());
  };
  const prepare = async (style) => {
    const { title = {}, body = {}, ...rest } = style;
    const { font: titleUrl, ...titleText } = title;
    const { font: bodyUrl, ...bodyText } = body;
    const [titleFont, bodyFont] = await Promise.all([font(titleUrl), font(bodyUrl)]);
    return [{ ...rest, title: titleText, body: bodyText }, titleFont, bodyFont];
  };
  let applied = Promise.resolve();
  return Object.freeze({
    setStyle(style = {}) {
      const prepared = prepare(style);
      const previous = applied.catch(() => {});
      applied = Promise.all([prepared, previous]).then(([request]) => op_chrome_set_style(...request));
      return applied;
    },
  });
}
