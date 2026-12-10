  const EMPTY_MEDIA = Object.freeze({ source: null, currentTime: 0, duration: null, paused: true, ended: false, ready: false, error: false, volume: 1, muted: false, width: 0, height: 0 });
  class HTMLMediaElement extends HTMLElement {
    constructor(id, info) {
      super(id, info);
      this.__media = ops.op_media_state(this.__id) ?? EMPTY_MEDIA;
      this.__pendingPlay = [];
    }
    get currentSrc() { return this.__media.source ?? ""; }
    get currentTime() { return this.__media.currentTime; }
    set currentTime(value) {
      const currentTime = ops.op_media_seek(this.__id, Math.max(0, Number(value) || 0));
      this.__media = { ...this.__media, currentTime, ended: false };
      this.__fire("seeking", "timeupdate", "seeked");
    }
    get duration() { return this.__media.duration ?? NaN; }
    get paused() { return this.__media.paused; }
    get ended() { return this.__media.ended; }
    get readyState() { return this.__media.ready ? 4 : 0; }
    get error() { return this.__media.error ? { code: 4, message: "" } : null; }
    get volume() { return this.__media.volume; }
    set volume(value) {
      const volume = Number(value);
      if (!(volume >= 0 && volume <= 1)) throw new DOMException("The volume must be between 0 and 1", "IndexSizeError");
      this.__configure({ volume });
    }
    get muted() { return this.__media.muted; }
    set muted(value) { this.__configure({ muted: Boolean(value) }); }
    canPlayType(type) {
      return /^audio\/(wav|x-wav|wave|mpeg|mp3|ogg|flac|x-flac|mp4|aac|x-m4a)\b/i.test(String(type)) ? "maybe" : "";
    }
    load() {
      ops.op_media_load(this.__id);
      this.__sourceChanged();
    }
    play() {
      if (this.__media.error) {
        return Promise.reject(new DOMException("The element has no supported sources", "NotSupportedError"));
      }
      if (!this.__media.paused && this.__media.ready) return Promise.resolve();
      const promise = new Promise((resolve, reject) => this.__pendingPlay.push({ resolve, reject }));
      if (this.__media.paused) {
        const ended = this.__media.ended;
        this.__media = { ...this.__media, paused: false, ended: false, currentTime: ended ? 0 : this.__media.currentTime };
        ops.op_media_play(this.__id);
        this.__fire("play", ...(this.__media.ready ? ["playing"] : []));
      }
      return promise;
    }
    pause() {
      if (this.__media.paused) return;
      const currentTime = ops.op_media_pause(this.__id);
      this.__media = { ...this.__media, paused: true, currentTime };
      this.__rejectPlay("AbortError", "The play() request was interrupted by a call to pause()");
      this.__fire("pause");
    }
    setAttribute(name, value) {
      const unchanged = this.getAttribute(name) === String(value);
      super.setAttribute(name, value);
      if (this.__attributeName(name) !== "src") return;
      if (unchanged) ops.op_media_load(this.__id);
      this.__sourceChanged();
    }
    removeAttribute(name) {
      const present = this.hasAttribute(name);
      super.removeAttribute(name);
      if (present && this.__attributeName(name) === "src") this.__sourceChanged();
    }
    __sourceChanged() {
      this.__rejectPlay("AbortError", "The play() request was interrupted by a new load request");
      this.__media = ops.op_media_state(this.__id) ?? EMPTY_MEDIA;
      if (this.__media.error) this.__fire("error");
      else if (this.__media.source) this.__fire("emptied", "loadstart", ...(this.__media.paused ? [] : ["play"]));
    }
    __configure(changes) {
      const { volume, muted } = { ...this.__media, ...changes };
      ops.op_media_configure(this.__id, volume, muted);
      this.__media = { ...this.__media, volume, muted };
      this.__fire("volumechange");
    }
    __syncMedia(state) {
      this.__media = state;
    }
    __settle(type) {
      if (type === "error") this.__rejectPlay("NotSupportedError", "The element has no supported sources");
      if (type !== "playing") return;
      const pending = this.__pendingPlay;
      this.__pendingPlay = [];
      for (const { resolve } of pending) resolve();
    }
    __rejectPlay(name, message) {
      const pending = this.__pendingPlay;
      this.__pendingPlay = [];
      for (const { reject } of pending) reject(new DOMException(message, name));
    }
    __fire(...types) {
      queueMicrotask(() => {
        for (const type of types) {
          this.dispatchEvent(new Event(type));
          this.__settle(type);
        }
      });
    }
  }
  reflectAttrs(HTMLMediaElement, { src: "src" }, { loop: "loop", autoplay: "autoplay" });
  class HTMLAudioElement extends HTMLMediaElement {}
  class HTMLVideoElement extends HTMLMediaElement {
    attachShader(preset) {
      return attachShader(this, preset);
    }
    get videoWidth() { return this.__media.width; }
    get videoHeight() { return this.__media.height; }
    canPlayType(type) {
      return /^video\/(mp4|quicktime|x-matroska|webm)\b/i.test(String(type)) ? "maybe" : "";
    }
  }
  function Audio(src) {
    const audio = documentNode.createElement("audio");
    if (src !== undefined) audio.src = src;
    return audio;
  }
