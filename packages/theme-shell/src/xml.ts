export type XmlNode = {
  name: string;
  attributes: Record<string, string>;
  children: XmlNode[];
  text: string;
  parent: XmlNode | null;
};

const entities: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: "\"", apos: "'" };

export class XmlParser {
  private position = 0;

  private constructor(private source: string) {}

  static parse(source: string): XmlNode {
    const document: XmlNode = { name: "#document", attributes: {}, children: [], text: "", parent: null };
    new XmlParser(source.replace(/^﻿/, "")).content(document);
    return document;
  }

  private static decode(text: string) {
    return text.replace(/&(#x[0-9a-f]+|#\d+|\w+);/gi, (match, entity: string) => {
      if (entity[0] !== "#") return entities[entity] ?? match;
      return String.fromCodePoint(entity[1] === "x" || entity[1] === "X" ? parseInt(entity.slice(2), 16) : parseInt(entity.slice(1), 10));
    });
  }

  private content(parent: XmlNode) {
    while (this.position < this.source.length) {
      const next = this.source.indexOf("<", this.position);
      const end = next < 0 ? this.source.length : next;
      if (end > this.position && !parent.text) parent.text = XmlParser.decode(this.source.slice(this.position, end)).trim();
      this.position = end;
      if (next < 0) return;
      if (this.source.startsWith("</", next)) {
        this.position = this.skip(">", next);
        return;
      }
      if (this.source.startsWith("<!--", next)) this.position = this.skip("-->", next);
      else if (this.source.startsWith("<![CDATA[", next)) {
        const close = this.source.indexOf("]]>", next);
        if (close < 0) throw new Error("Unterminated CDATA section");
        if (!parent.text) parent.text = this.source.slice(next + 9, close).trim();
        this.position = close + 3;
      } else if (this.source.startsWith("<?", next)) this.position = this.skip("?>", next);
      else if (this.source.startsWith("<!", next)) this.position = this.skip(">", next);
      else this.element(parent);
    }
  }

  private skip(terminator: string, from: number) {
    const index = this.source.indexOf(terminator, from);
    return index < 0 ? this.source.length : index + terminator.length;
  }

  private element(parent: XmlNode) {
    const tag = /^<([^\s/>]+)/.exec(this.source.slice(this.position, this.position + 256));
    if (!tag) {
      this.position++;
      return;
    }
    const node: XmlNode = { name: tag[1], attributes: {}, children: [], text: "", parent };
    this.position += tag[0].length;
    const attribute = /\s*([^\s=/>]+)\s*=\s*("([^"]*)"|'([^']*)')|\s*(\/?>)/y;
    for (;;) {
      attribute.lastIndex = this.position;
      const match = attribute.exec(this.source);
      if (!match) {
        this.position = this.skip(">", this.position);
        break;
      }
      this.position = attribute.lastIndex;
      if (match[5]) {
        parent.children.push(node);
        if (match[5] === ">") this.content(node);
        return;
      }
      node.attributes[match[1]] = XmlParser.decode(match[3] ?? match[4] ?? "");
    }
    parent.children.push(node);
  }
}
