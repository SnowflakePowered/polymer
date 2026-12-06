import type { ServiceEvent } from "polymer:api";
import { connect, type IpcPipe } from "polymer:ipc";
import { library } from "polymer:library";
import { config } from "polymer:plugin";
import { pid } from "polymer:sys";

const CLIENT_ID = "1559248973582311455";
const RETRY_MS = 15_000;
const PIPES = ["", "app/com.discordapp.Discord/", "snap.discord/"]
  .flatMap(prefix => Array.from({ length: 10 }, (_, index) => `${prefix}discord-ipc-${index}`));
const OP = { handshake: 0, frame: 1, close: 2, ping: 3, pong: 4 } as const;

type Frame = { op: number; data: any };
type Playing = { launch: number; title: string; cover: string | null; start: number };

const encoder = new TextEncoder();
const decoder = new TextDecoder();

class Connection {
  readonly #pipe: IpcPipe;
  readonly #writer: WritableStreamDefaultWriter<Uint8Array>;

  private constructor(pipe: IpcPipe) {
    this.#pipe = pipe;
    this.#writer = pipe.writable.getWriter();
  }

  static async open(onClose: () => void): Promise<Connection | null> {
    for (const name of PIPES) {
      const pipe = await connect(name).catch(() => null);
      if (!pipe) continue;
      const connection = new Connection(pipe);
      const frames = connection.#frames();
      await connection.send(OP.handshake, { v: 1, client_id: CLIENT_ID });
      const ready = await frames.next().catch(() => null);
      if (ready?.value?.data?.evt !== "READY") {
        console.warn("Discord refused the connection:", ready?.value?.data?.message);
        pipe.close();
        continue;
      }
      void connection.#drain(frames).finally(onClose);
      return connection;
    }
    return null;
  }

  async send(op: number, data: unknown): Promise<void> {
    const body = encoder.encode(JSON.stringify(data));
    const frame = new Uint8Array(8 + body.length);
    const header = new DataView(frame.buffer);
    header.setUint32(0, op, true);
    header.setUint32(4, body.length, true);
    frame.set(body, 8);
    await this.#writer.write(frame);
  }

  async *#frames(): AsyncGenerator<Frame> {
    const reader = this.#pipe.readable.getReader();
    let buffer = new Uint8Array(0);
    while (true) {
      while (buffer.length >= 8) {
        const header = new DataView(buffer.buffer, buffer.byteOffset, 8);
        const length = header.getUint32(4, true);
        if (buffer.length < 8 + length) break;
        yield { op: header.getUint32(0, true), data: JSON.parse(decoder.decode(buffer.subarray(8, 8 + length))) };
        buffer = buffer.slice(8 + length);
      }
      const { done, value } = await reader.read();
      if (done) return;
      const joined = new Uint8Array(buffer.length + value.length);
      joined.set(buffer);
      joined.set(value, buffer.length);
      buffer = joined;
    }
  }

  async #drain(frames: AsyncGenerator<Frame>): Promise<void> {
    try {
      for await (const frame of frames) {
        if (frame.op === OP.ping) await this.send(OP.pong, frame.data);
        else if (frame.op === OP.close) break;
        else if (frame.data?.evt === "ERROR") console.warn("Discord rejected the activity:", frame.data.data?.message);
      }
    } catch (error) {
      console.warn("Discord connection failed:", error);
    }
    this.#pipe.close();
  }
}

let connection: Connection | null = null;
let playing: Playing | null = null;
let presence: { launch: number; text: string | null } | null = null;
let retry: ReturnType<typeof setTimeout> | undefined;
let pending: Promise<void> = Promise.resolve();
let nonce = 0;

function text(value: string): string {
  const trimmed = value.trim().slice(0, 128);
  return trimmed.length < 2 ? trimmed.padEnd(2, "​") : trimmed;
}

function activity(): Record<string, unknown> | undefined {
  if (!playing) return undefined;
  const state = presence?.launch === playing.launch ? presence.text : null;
  return {
    type: 0,
    status_display_type: 2,
    details: text(playing.title),
    ...(state ? { state: text(state) } : {}),
    timestamps: { start: Math.floor(playing.start / 1000) },
    ...(playing.cover ? { assets: { large_image: playing.cover, large_text: text(playing.title) } } : {}),
  };
}

async function publish(): Promise<void> {
  clearTimeout(retry);
  retry = undefined;
  if (!playing && !connection) return;
  connection ??= await Connection.open(() => {
    connection = null;
    if (playing) update();
  });
  if (!connection) {
    if (playing) retry = setTimeout(update, RETRY_MS);
    return;
  }
  await connection.send(OP.frame, {
    cmd: "SET_ACTIVITY",
    args: { pid, activity: activity() },
    nonce: String(++nonce),
  });
}

function update(): Promise<void> {
  pending = pending.then(publish).catch(error => console.warn("Could not update Discord:", error));
  return pending;
}

async function describe(event: ServiceEvent): Promise<Playing> {
  const launchable = event.launchable ? await library.launchables.get(event.launchable) : null;
  const game = launchable ? await library.games.get(launchable.parentBinaryId ?? launchable.binaryId) : null;
  const cover = game?.metadata
    .filter(metadata => metadata.key === "media.boxart.front")
    .sort((a, b) => a.ordinal - b.ordinal)
    .map(metadata => metadata.data.kind === "media" ? metadata.data.sourceUrl : null)
    .find(url => url?.startsWith("https://")) ?? null;
  return { launch: event.launch, title: game?.title ?? "a game", cover, start: event.at };
}

export async function onEvent(event: ServiceEvent): Promise<void> {
  if (config.enabled === false) return;
  if (event.name === "launch.ready") {
    playing = await describe(event);
  } else if (event.name === "launch.closed") {
    if (playing?.launch === event.launch) playing = null;
    if (presence?.launch === event.launch) presence = null;
  } else if (event.name === "launch.achievementsessionchange") {
    const session = event.detail as { presence?: string | null } | null;
    presence = { launch: event.launch, text: session?.presence ?? null };
    if (playing?.launch !== event.launch) return;
  }
  await update();
}
