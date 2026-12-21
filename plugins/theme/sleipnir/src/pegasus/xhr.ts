type Reader = (path: string) => string | null;

/** The QML `XMLHttpRequest`: theme files are read from the theme, other URLs are fetched. */
export class XmlHttpRequest {
  static readonly UNSENT = 0;
  static readonly OPENED = 1;
  static readonly HEADERS_RECEIVED = 2;
  static readonly LOADING = 3;
  static readonly DONE = 4;
  readyState = 0;
  status = 0;
  statusText = "";
  responseText = "";
  response: unknown = "";
  responseType = "";
  timeout = 0;
  onreadystatechange: (() => void) | null = null;
  onload: (() => void) | null = null;
  onerror: (() => void) | null = null;
  private method = "GET";
  private url = "";
  private headers: Record<string, string> = {};
  private aborted = false;

  constructor(private readonly read: Reader) {}

  static of(read: Reader) {
    return class extends XmlHttpRequest {
      constructor() {
        super(read);
      }
    };
  }

  open(method: string, url: unknown) {
    Object.assign(this, { method: method.toUpperCase(), url: String(url), aborted: false, headers: {} });
    this.change(XmlHttpRequest.OPENED);
  }

  setRequestHeader(name: string, value: string) {
    this.headers[name] = value;
  }

  getResponseHeader() {
    return null;
  }

  getAllResponseHeaders() {
    return "";
  }

  abort() {
    this.aborted = true;
  }

  send(body?: string) {
    void this.perform(body);
  }

  private async perform(body?: string) {
    try {
      if (/^(https?|data|blob):/i.test(this.url)) {
        const response = await fetch(this.url, { method: this.method, headers: this.headers, body: this.method === "GET" ? undefined : body });
        return this.finish(response.status, response.statusText, await response.text());
      }
      await Promise.resolve();
      const text = this.read(decodeURIComponent(this.url.replace(/^(file|qrc):\/*/i, "").replace(/^theme-data:\/*themes\/[^/]+\//i, "")));
      this.finish(text === null ? 404 : 200, text === null ? "Not Found" : "OK", text ?? "");
    } catch (error) {
      this.finish(0, String(error), "");
    }
  }

  private finish(status: number, statusText: string, text: string) {
    if (this.aborted) return;
    let response: unknown = text;
    if (this.responseType === "json") try { response = JSON.parse(text); } catch { response = null; }
    Object.assign(this, { status, statusText, responseText: text, response });
    for (const state of [XmlHttpRequest.HEADERS_RECEIVED, XmlHttpRequest.LOADING, XmlHttpRequest.DONE]) this.change(state);
    this.call(status ? this.onload : this.onerror);
  }

  private change(state: number) {
    this.readyState = state;
    this.call(this.onreadystatechange);
  }

  private call(handler: (() => void) | null) {
    try {
      handler?.call(this);
    } catch (error) {
      console.warn(`sleipnir: XMLHttpRequest handler failed ${error}`);
    }
  }
}
