(() => {
  const config = __POLYMER_LOGIN__;
  if (window.top !== window || !config.origins.includes(location.origin)) return;
  const post = message => chrome.webview.postMessage(JSON.stringify(message));
  if (config.stylesheet !== null) {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(config.stylesheet);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  }
  document.addEventListener("submit", event => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement)) return;
    const fields = {};
    for (const [key, name] of Object.entries(config.fields)) {
      const element = form.elements.namedItem(name);
      if (element === null || typeof element.value !== "string") return;
      fields[key] = element.value;
    }
    post({ kind: "captured", fields });
  }, true);
  chrome.webview.addEventListener("message", async event => {
    const { id, url, method, headers, body } = event.data;
    try {
      const response = await fetch(url, { method, headers, body: body ?? undefined, credentials: "include" });
      post({ kind: "fetched", id, status: response.status, url: response.url, text: await response.text() });
    } catch (error) {
      post({ kind: "fetched", id, error: String(error) });
    }
  });
})();
