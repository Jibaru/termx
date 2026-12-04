// Writes the alert sounds of termx (`apps/desktop/src/assets/sounds/*.wav`)
// from a few sine tones, so that their licence is the licence of termx:
// nothing is sampled or downloaded.
//
//     node scripts/sounds/generate.mjs
//
// The output is deterministic: running it again gives the same bytes.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const RATE = 22_050;
const OUT = join(dirname(fileURLToPath(import.meta.url)), "../../apps/desktop/src/assets/sounds");

/**
 * A note: `freq` in hertz, starting at `at` seconds, lasting `length`
 * seconds, at `gain` (0 to 1), with a soft bell-like envelope and a quiet
 * octave above it.
 */
function note(samples, { freq, at, length, gain }) {
  const start = Math.round(at * RATE);
  const count = Math.round(length * RATE);
  const attack = Math.round(0.006 * RATE);
  for (let i = 0; i < count && start + i < samples.length; i++) {
    const t = i / RATE;
    const rise = Math.min(1, i / attack);
    const decay = Math.exp(-t * (5 / length));
    // A short fade at the very end, so that nothing clicks.
    const tail = Math.min(1, (count - i) / attack);
    const tone =
      Math.sin(2 * Math.PI * freq * t) + 0.25 * Math.sin(2 * Math.PI * freq * 2 * t) * decay;
    samples[start + i] += gain * rise * decay * tail * tone;
  }
}

function render(length, notes) {
  const samples = new Float64Array(Math.round(length * RATE));
  for (const each of notes) note(samples, each);
  return samples;
}

/** 16-bit mono PCM WAV. */
function wav(samples) {
  const data = Buffer.alloc(samples.length * 2);
  for (let i = 0; i < samples.length; i++) {
    const value = Math.max(-1, Math.min(1, samples[i] ?? 0));
    data.writeInt16LE(Math.round(value * 32_767), i * 2);
  }
  const header = Buffer.alloc(44);
  header.write("RIFF", 0, "ascii");
  header.writeUInt32LE(36 + data.length, 4);
  header.write("WAVE", 8, "ascii");
  header.write("fmt ", 12, "ascii");
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20); // PCM
  header.writeUInt16LE(1, 22); // mono
  header.writeUInt32LE(RATE, 24);
  header.writeUInt32LE(RATE * 2, 28);
  header.writeUInt16LE(2, 32);
  header.writeUInt16LE(16, 34);
  header.write("data", 36, "ascii");
  header.writeUInt32LE(data.length, 40);
  return Buffer.concat([header, data]);
}

const SOUNDS = {
  // Two notes going up, E5 then A5: a question.
  waiting: render(0.42, [
    { freq: 659.25, at: 0, length: 0.2, gain: 0.32 },
    { freq: 880.0, at: 0.13, length: 0.29, gain: 0.32 },
  ]),
  // One soft high note, C6: something finished.
  done: render(0.36, [{ freq: 1046.5, at: 0, length: 0.36, gain: 0.3 }]),
  // Two notes going down, A4 then E4: something went wrong.
  error: render(0.44, [
    { freq: 440.0, at: 0, length: 0.2, gain: 0.36 },
    { freq: 329.63, at: 0.14, length: 0.3, gain: 0.36 },
  ]),
};

mkdirSync(OUT, { recursive: true });
for (const [name, samples] of Object.entries(SOUNDS)) {
  const file = join(OUT, `${name}.wav`);
  writeFileSync(file, wav(samples));
  console.log(`${file}: ${String(samples.length)} samples`);
}
