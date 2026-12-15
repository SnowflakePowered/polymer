/** Stateless challenges for unpacked plugins: `expiry.random.mac`, MACed with `NONCE_KEY`. */
export class Nonce {
  private static readonly LIFETIME = 300;

  private constructor(private readonly key: CryptoKey) {}

  static async create(env: Env): Promise<Nonce> {
    const secret = new TextEncoder().encode(env.NONCE_KEY);
    return new Nonce(await crypto.subtle.importKey("raw", secret, { name: "HMAC", hash: "SHA-256" }, false, ["sign", "verify"]));
  }

  async issue(): Promise<{ nonce: string; expiresAt: number }> {
    const expiresAt = Math.floor(Date.now() / 1000) + Nonce.LIFETIME;
    const random = Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) => byte.toString(16).padStart(2, "0")).join("");
    const body = `${expiresAt}.${random}`;
    const mac = new Uint8Array(await crypto.subtle.sign("HMAC", this.key, new TextEncoder().encode(body)));
    return { nonce: `${body}.${btoa(String.fromCharCode(...mac))}`, expiresAt };
  }

  async check(nonce: string): Promise<boolean> {
    const [expiry, random, mac] = nonce.split(".");
    if (!expiry || !random || !mac || Number(expiry) < Date.now() / 1000) return false;
    try {
      const signature = Uint8Array.from(atob(mac), (char) => char.charCodeAt(0));
      return await crypto.subtle.verify("HMAC", this.key, signature, new TextEncoder().encode(`${expiry}.${random}`));
    } catch {
      return false;
    }
  }
}
