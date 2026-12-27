import type { Direction } from "@polymer-fe/frontend/navigation";
import type { KeyDefinition, KeyRows } from "@polymer-fe/frontend/text-input";

const accents: Record<string, string> = {
  a: "àáâäãåą", c: "çćč", d: "ď", e: "éèêëę", g: "ğ", i: "íìîï", l: "ł", n: "ñń",
  o: "óòôöõø", r: "ř", s: "śšß", t: "ť", u: "úùûü", y: "ýÿ", z: "źżž",
};

export class KeyLayout {
  private pages: KeyRows[];
  page = 0;
  row = 0;
  column = 0;
  private anchor = 0;

  constructor(style: string) {
    if (style === "auto") {
      const language = (navigator.language || "en").split("-")[0];
      style = language === "fr" ? "azerty" : /^(bs|cs|de|hr|hu|sk|sl|sr)$/.test(language) ? "qwertz" : "qwerty";
    }
    const letters = style === "azerty" ? ["azertyuiop", "qsdfghjklm", "wxcvbn,."]
      : style === "qwertz" ? ["qwertzuiop", "asdfghjkl", "yxcvbnm,."] : ["qwertyuiop", "asdfghjkl", "zxcvbnm,."];
    this.pages = [letters, ["1234567890", "@#$%&-+()", "!\"':;/?,."], ["~`|•√π÷×{}", "_=\\^[]€£¥", "<>°©®™¿,."]]
      .map(([top, middle, lower], i) => {
        const chars = (text: string): KeyDefinition[] => [...text].map(char => ({ char }));
        const second = chars(middle);
        const third: KeyDefinition[] = [{ command: "shift" }, ...chars(lower)];
        (second.length < 10 ? second : third).push({ command: "backspace" });
        return [chars(top), second, third, [
          { command: "symbols", label: i ? "abc" : "?1", span: 2 },
          { command: "space", span: 6 }, { command: "submit", span: 2 },
        ]];
      });
  }

  get rows() { return this.pages[this.page]; }
  get current() { return this.rows[this.row]?.[this.column]; }

  variants(key: KeyDefinition, uppercase: boolean) {
    if (!key || !("char" in key)) return [];
    return [...(accents[key.char] ?? "")].map(letter => uppercase && letter !== "ß" ? letter.toUpperCase() : letter);
  }

  focus(row: number, column: number) {
    this.row = row;
    this.column = column;
    if (row < 0) return;
    const keys = this.rows[row];
    const start = keys.slice(0, column).reduce((sum, key) => sum + (key.span ?? 1), 0);
    this.anchor = start + Math.floor((keys[column].span ?? 1) / 2);
  }

  move(direction: Direction) {
    const keys = this.rows[this.row];
    if (direction === "left" || direction === "right") {
      if (keys) this.focus(this.row, (this.column + keys.length + (direction === "left" ? -1 : 1)) % keys.length);
      return;
    }
    if (direction === "up" && this.row === 0) return this.focus(-1, 0);
    this.row = this.row < 0 ? (direction === "up" ? 3 : 0) : (this.row + (direction === "up" ? 3 : 1)) % 4;
    let end = 0;
    this.column = this.rows[this.row].findIndex(key => (end += key.span ?? 1) > this.anchor);
  }
}
