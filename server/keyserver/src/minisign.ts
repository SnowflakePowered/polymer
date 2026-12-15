const decode = (text: string): Uint8Array<ArrayBuffer> => Uint8Array.from(atob(text), (char) => char.charCodeAt(0));

const hex = (bytes: Uint8Array): string => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

/** A minisign public key: `Ed` ‖ key id (8) ‖ Ed25519 key (32), in base64. */
export class MinisignKey {
  private constructor(
    readonly keyId: string,
    private readonly key: CryptoKey,
  ) {}

  static async parse(text: string): Promise<MinisignKey | null> {
    const bytes = decode(text.trim());
    if (bytes.length !== 42 || bytes[0] !== 0x45 || bytes[1] !== 0x64) return null;
    const key = await crypto.subtle.importKey("raw", bytes.slice(10), { name: "Ed25519" }, false, ["verify"]);
    return new MinisignKey(hex(bytes.subarray(2, 10)), key);
  }

  async verify(signature: Uint8Array<ArrayBuffer>, message: Uint8Array<ArrayBuffer>): Promise<boolean> {
    return crypto.subtle.verify({ name: "Ed25519" }, this.key, signature, message);
  }
}

/** A prehashed (`ED`) minisign signature, as written by `polymer-pack sign`. */
export class MinisignSignature {
  private constructor(
    readonly keyId: string,
    private readonly signature: Uint8Array<ArrayBuffer>,
    readonly trustedComment: string,
    private readonly globalSignature: Uint8Array<ArrayBuffer>,
  ) {}

  static parse(text: string): MinisignSignature | null {
    const lines = text.trim().split(/\r?\n/);
    const comment = lines[2]?.match(/^trusted comment: (.*)$/)?.[1];
    if (lines.length !== 4 || comment === undefined) return null;
    try {
      const blob = decode(lines[1]!);
      const global = decode(lines[3]!);
      if (blob.length !== 74 || blob[0] !== 0x45 || blob[1] !== 0x44 || global.length !== 64) return null;
      return new MinisignSignature(hex(blob.subarray(2, 10)), blob.slice(10), comment, global);
    } catch {
      return null;
    }
  }

  /** Checks the signature over a BLAKE2b-512 digest, and the global signature over the trusted comment. */
  async verify(key: MinisignKey, digest: Uint8Array<ArrayBuffer>): Promise<boolean> {
    if (key.keyId !== this.keyId || digest.length !== 64) return false;
    const comment = new TextEncoder().encode(this.trustedComment);
    const global = new Uint8Array(this.signature.length + comment.length);
    global.set(this.signature);
    global.set(comment, this.signature.length);
    return (await key.verify(this.signature, digest)) && (await key.verify(this.globalSignature, global));
  }

  /** The `key=value` pairs of the trusted comment. */
  fields(): Map<string, string> {
    return new Map(
      this.trustedComment.split(" ").flatMap((pair) => {
        const at = pair.indexOf("=");
        return at > 0 ? [[pair.slice(0, at), pair.slice(at + 1)] as const] : [];
      }),
    );
  }
}

export { decode };
