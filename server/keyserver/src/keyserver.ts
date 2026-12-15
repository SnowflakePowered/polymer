import { blake2b } from "@noble/hashes/blake2.js";

import { IndexMirror } from "./index-mirror";
import { decode, MinisignSignature } from "./minisign";
import { Nonce } from "./nonce";

type ReleaseRequest = { hash?: string; signature?: string; secrets?: string[] };
type DebugRequest = { id?: string; nonce?: string; signature?: string; secrets?: string[] };
type Attested = { id: string; version: string | null; keyId: string };

/** Releases granted secrets to plugins whose signature checks out against polymer-index. */
export class Keyserver {
  private static readonly LIFETIME = 24 * 60 * 60;

  private constructor(
    private readonly env: Env,
    private readonly index: IndexMirror,
  ) {}

  static async create(env: Env): Promise<Keyserver | null> {
    const index = (await IndexMirror.load(env)) ?? (await IndexMirror.sync(env).catch(() => null));
    return index ? new Keyserver(env, index) : null;
  }

  static reply(status: number, body: unknown): Response {
    if (status === 403) console.log(JSON.stringify({ event: "denied", body }));
    return Response.json(body, { status, headers: { "Cache-Control": "no-store" } });
  }

  /** A packed plugin: the release signature over the BLAKE2b-512 digest of its asar. */
  async release(request: ReleaseRequest): Promise<Response> {
    const signature = MinisignSignature.parse(request.signature ?? "");
    if (!signature || !/^[A-Za-z0-9+/]{86}==$/.test(request.hash ?? "")) return Keyserver.reply(400, { error: "expected a BLAKE2b-512 hash and signature" });
    const fields = signature.fields();
    const id = fields.get("id");
    const version = fields.get("version");
    if (!id || !version) return Keyserver.reply(400, { error: "the trusted comment is not 'id=… version=…'" });
    const digest = decode(request.hash!);
    return this.attest({ id, version, keyId: signature.keyId }, signature, digest, request.secrets);
  }

  /** An unpacked plugin: a fresh nonce signed with the author's key, trusted comment `id=… keyserver=<origin>`. */
  async debug(request: DebugRequest, origin: string): Promise<Response> {
    const signature = MinisignSignature.parse(request.signature ?? "");
    if (!signature || !request.nonce || !request.id) return Keyserver.reply(400, { error: "expected id, nonce and signature" });
    const fields = signature.fields();
    if (fields.get("id") !== request.id) return Keyserver.reply(403, { error: "the signature is not for this plugin" });
    if (fields.get("keyserver") !== origin) return Keyserver.reply(403, { error: "the signature is not for this keyserver" });
    if (!(await (await Nonce.create(this.env)).check(request.nonce))) return Keyserver.reply(403, { error: "the nonce is invalid or expired" });
    const digest = blake2b(new TextEncoder().encode(request.nonce), { dkLen: 64 });
    return this.attest({ id: request.id, version: null, keyId: signature.keyId }, signature, digest, request.secrets);
  }

  private async attest(attested: Attested, signature: MinisignSignature, digest: Uint8Array<ArrayBuffer>, names: string[] = []): Promise<Response> {
    const keys = await this.index.keysFor(attested.id);
    const verified = await Promise.all(keys.map((key) => signature.verify(key, digest)));
    if (!verified.includes(true)) return Keyserver.reply(403, { error: "no key registered for this plugin signed this request" });
    if (await this.revoked(attested)) return Keyserver.reply(403, { error: "this plugin has been revoked" });
    const granted = (await this.env.STORE.get<string[]>(`grant:${attested.id}`, "json")) ?? [];
    const denied = names.filter((name) => !granted.includes(name));
    if (names.length === 0 || denied.length > 0) return Keyserver.reply(403, { error: "secrets not granted to this plugin", denied });
    const values = await Promise.all(names.map((name) => this.env.STORE.get<Record<string, string>>(`secret:${name}`, "json")));
    if (values.includes(null)) return Keyserver.reply(503, { error: "a granted secret is not configured" });
    console.log(JSON.stringify({ event: "attest", ...attested, secrets: names }));
    return Keyserver.reply(200, {
      secrets: Object.fromEntries(names.map((name, at) => [name, values[at]])),
      expiresAt: Math.floor(Date.now() / 1000) + Keyserver.LIFETIME,
    });
  }

  private async revoked({ id, version, keyId }: Attested): Promise<boolean> {
    const keys = [`revoked:${id}`, `revoked-key:${keyId}`, ...(version ? [`revoked:${id}@${version}`] : [])];
    const found = await Promise.all(keys.map((key) => this.env.STORE.get(key)));
    return found.some((value) => value !== null);
  }
}
