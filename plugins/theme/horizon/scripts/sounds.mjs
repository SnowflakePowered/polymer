import { mkdirSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const RATE = 48000;

class Sound {
  constructor(seconds) {
    this.samples = new Float32Array(Math.ceil(seconds * RATE));
  }

  tone({ at = 0, from, to = from, glide = 0.01, decay, gain = 1, attack = 0.001 }) {
    const start = Math.round(at * RATE);
    let phase = 0;
    for (let index = start; index < this.samples.length; index++) {
      const t = (index - start) / RATE;
      const envelope = Math.min(1, t / attack) * Math.exp(-t / decay);
      if (envelope < 1e-5 && t > attack) break;
      this.samples[index] += Math.sin(phase) * envelope * gain;
      phase += 2 * Math.PI * (to + (from - to) * Math.exp(-t / glide)) / RATE;
    }
    return this;
  }

  noise({ at = 0, decay, cutoff, gain = 1, seed = 1 }) {
    const start = Math.round(at * RATE);
    const alpha = Math.exp(-2 * Math.PI * cutoff / RATE);
    let state = seed, low = 0;
    for (let index = start; index < this.samples.length; index++) {
      const t = (index - start) / RATE;
      if (t > decay * 12) break;
      state = (state * 1664525 + 1013904223) >>> 0;
      const white = state / 2 ** 31 - 1;
      low = alpha * low + (1 - alpha) * white;
      this.samples[index] += (white - low) * Math.exp(-t / decay) * gain;
    }
    return this;
  }

  wav(peak = 0.5) {
    const max = this.samples.reduce((value, sample) => Math.max(value, Math.abs(sample)), 0) || 1;
    const buffer = Buffer.alloc(44 + this.samples.length * 2);
    buffer.write("RIFF", 0); buffer.writeUInt32LE(36 + this.samples.length * 2, 4); buffer.write("WAVE", 8);
    buffer.write("fmt ", 12); buffer.writeUInt32LE(16, 16); buffer.writeUInt16LE(1, 20); buffer.writeUInt16LE(1, 22);
    buffer.writeUInt32LE(RATE, 24); buffer.writeUInt32LE(RATE * 2, 28); buffer.writeUInt16LE(2, 32); buffer.writeUInt16LE(16, 34);
    buffer.write("data", 36); buffer.writeUInt32LE(this.samples.length * 2, 40);
    this.samples.forEach((sample, index) => buffer.writeInt16LE(Math.round(sample / max * peak * 32767), 44 + index * 2));
    return buffer;
  }
}

const sounds = {
  move: new Sound(0.02)
    .tone({ from: 3192, to: 2969, glide: 0.002302, decay: 0.002048, gain: 1.297, attack: 0.001695 })
    .tone({ from: 2426, to: 2772, glide: 0.002131, at: 0.00001042, decay: 0.002976, gain: 0.3504, attack: 0.0003333 })
    .tone({ from: 6353, to: 3171, glide: 0.002378, at: 0.00009374, decay: 0.001607, gain: 0.5869, attack: 0.0006458 })
    .noise({ at: 0.0007183, decay: 0.0001214, cutoff: 3115, gain: 0.095 }),
  select: new Sound(0.03)
    .tone({ from: 4090, to: 2131, glide: 0.0003455, at: 0.0009429, decay: 0.003525, gain: 2.454, attack: 0.0003333 })
    .tone({ from: 10970, to: 6298, glide: 0.0002007, decay: 0.001707, gain: 1.001, attack: 0.0007708 })
    .noise({ decay: 0.00172, cutoff: 604.7, gain: 0.06684 }),
  back: new Sound(0.06)
    .tone({ from: 3241, to: 2624, glide: 0.006328, at: 0.0007562, decay: 0.001927, gain: 3.678, attack: 0.002793 })
    .tone({ from: 2291, to: 2826, glide: 0.002883, at: 0.00001789, decay: 0.004812, gain: 0.4459, attack: 0.00158 })
    .tone({ from: 5012, to: 6048, glide: 0.006838, at: 0.00002551, decay: 0.002154, gain: 0.3568, attack: 0.0007871 })
    .noise({ at: 0.0006855, decay: 0.003751, cutoff: 2164, gain: 0.02506 }),
  blocked: new Sound(0.1)
    .tone({ from: 1830, to: 418.6, glide: 0.008323, at: 0.0006348, decay: 0.007554, gain: 1.711, attack: 0.0003876 })
    .tone({ from: 688.9, to: 944.6, glide: 0.04756, at: 0.00001721, decay: 0.004988, gain: 0.4007, attack: 0.0009852 })
    .tone({ from: 822.8, to: 171.9, glide: 0.00398, at: 0.03008, decay: 0.002622, gain: 4.16, attack: 0.0004732 })
    .tone({ from: 423.5, to: 648, glide: 0.01979, at: 0.03006, decay: 0.01326, gain: 2.011, attack: 0.000525 })
    .noise({ at: 0.0005833, decay: 0.002913, cutoff: 1415, gain: 0.1886 }),
  launch: new Sound(0.42)
    .tone({ from: 8660, at: 0.0005103, decay: 0.002496, gain: 0.4676, attack: 0.0002917 })
    .tone({ from: 4301, at: 0.008432, decay: 0.003312, gain: 0.5464, attack: 0.0002757 })
    .tone({ from: 1087, at: 0.006636, decay: 0.01521, gain: 0.6387, attack: 0.004351 })
    .tone({ from: 1100, at: 0.002206, decay: 0.1156, gain: 0.1296, attack: 0.003641 })
    .tone({ from: 1465, at: 0.05991, decay: 0.01414, gain: 0.9702, attack: 0.0009898 })
    .tone({ from: 1556, at: 0.05983, decay: 0.009951, gain: 0.4786, attack: 0.001054 })
    .tone({ from: 1468, at: 0.06021, decay: 0.1018, gain: 0.1356, attack: 0.001023 })
    .tone({ from: 4400, at: 0.06047, decay: 0.005547, gain: 0.7741, attack: 0.0005209 })
    .tone({ from: 3000, at: 0.06049, decay: 0.00475, gain: 0.3163, attack: 0.0005286 })
    .noise({ at: 0.007532, decay: 0.005418, cutoff: 5237, gain: 0.317 }),
};

const out = fileURLToPath(new URL("../src/assets/sounds/", import.meta.url));
mkdirSync(out, { recursive: true });
for (const [name, sound] of Object.entries(sounds)) writeFileSync(`${out}${name}.wav`, sound.wav(name === "launch" ? 0.4 : 0.5));
