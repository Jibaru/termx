// The sound of the promo videos, synthesised from nothing: no samples, no
// loops, nothing licensed. A calm spa-like bed: a warm pad on an open
// D major chord, a breath of filtered noise, and singing-bowl strikes and
// soft chimes on the moments of the picture (the island appears, Allow,
// done), through a small reverb. No beat, no drums, no voice.
//
//   pnpm audio      writes public/audio/loop.wav and public/audio/promo.wav
//
// The loop is periodic: every frequency and swell fits a whole number of
// times in its 15.6 s, and the tails of the strikes and of the reverb wrap
// round to its start, so that it loops without a seam. Both files are
// normalised to -20 LUFS integrated (measured with ffmpeg's ebur128), which
// needs ffmpeg on the PATH.

import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const SR = 48_000;
const TARGET_LUFS = -20;
const OUT = fileURLToPath(new URL("../public/audio/", import.meta.url));
const timeline = JSON.parse(readFileSync(new URL("../src/timeline.json", import.meta.url), "utf8"));

// --- Notes and randomness ------------------------------------------------------

const hz = (midi) => 440 * 2 ** ((midi - 69) / 12);
const NOTE = {
  D2: 38,
  A2: 45,
  D3: 50,
  E3: 52,
  Fs3: 54,
  A3: 57,
  D4: 62,
  Fs4: 66,
  A4: 69,
  D5: 74,
  Fs5: 78,
  A5: 81,
  D6: 86,
};

/** A small seeded generator (mulberry32), so that every render is the same. */
function random(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// --- The parts -----------------------------------------------------------------

/**
 * A track: `n` samples a channel. With `period`, it is circular: what is
 * added past its end wraps round to its start.
 */
function track(n, period = false) {
  const L = new Float32Array(n);
  const R = new Float32Array(n);
  const add = (i, l, r) => {
    if (i < 0 || i >= n) {
      if (!period) return;
      i = ((i % n) + n) % n;
    }
    L[i] += l;
    R[i] += r;
  };
  return { n, L, R, add, period };
}

/** In a loop of `seconds`, the frequency nearest `f` that fits a whole number of times. */
const fit = (f, seconds) => (seconds ? Math.max(1, Math.round(f * seconds)) / seconds : f);

/** The pad: each note of the chord, a few soft harmonics, doubled a hair apart so that it breathes. */
function pad(out, { gain, seconds }) {
  const voices = [
    { note: NOTE.D2, amp: 1.0, pan: 0.0 },
    { note: NOTE.A2, amp: 0.8, pan: -0.25 },
    { note: NOTE.D3, amp: 0.55, pan: 0.2 },
    { note: NOTE.E3, amp: 0.35, pan: -0.35 },
    { note: NOTE.Fs3, amp: 0.4, pan: 0.35 },
    { note: NOTE.A3, amp: 0.3, pan: -0.1 },
  ];
  const harmonics = [1, 0.32, 0.1, 0.035];
  const period = out.n / SR;
  for (const [v, voice] of voices.entries()) {
    const f0 = hz(voice.note);
    // A slow swell of each voice, a whole number of times in the piece.
    const swellRate = fit(1 / (period / (1 + (v % 3))), period);
    const swellPhase = v * 2.39;
    const parts = [];
    for (const [h, amp] of harmonics.entries()) {
      for (const detune of [-0.11, 0.13]) {
        parts.push({
          f: fit(f0 * (h + 1) + detune * (h + 1), seconds),
          amp: amp / 2,
          phase: v + h,
        });
      }
    }
    const l = Math.cos(((voice.pan + 1) * Math.PI) / 4);
    const r = Math.sin(((voice.pan + 1) * Math.PI) / 4);
    for (let i = 0; i < out.n; i++) {
      const t = i / SR;
      let s = 0;
      for (const p of parts) s += p.amp * Math.sin(2 * Math.PI * p.f * t + p.phase);
      const swell = 0.8 + 0.2 * Math.sin(2 * Math.PI * swellRate * t + swellPhase);
      const x = s * voice.amp * swell * gain;
      out.add(i, x * l, x * r);
    }
  }
}

/** One-pole filters, run over the signal twice when it is circular, so that its end meets its start. */
function onePole(x, cutoff, kind, circular) {
  const a = Math.exp((-2 * Math.PI * cutoff) / SR);
  const y = new Float32Array(x.length);
  let state = 0;
  const passes = circular ? 2 : 1;
  for (let pass = 0; pass < passes; pass++) {
    for (let i = 0; i < x.length; i++) {
      state = (1 - a) * x[i] + a * state;
      y[i] = kind === "low" ? state : x[i] - state;
    }
  }
  return y;
}

/** Air: soft noise between 400 Hz and 2.4 kHz, swelling slowly, a little wider than the pad. */
function air(out, { gain, seed }) {
  const rnd = random(seed);
  const period = out.n / SR;
  const swellRate = fit(1 / period, period);
  for (const [channel, data] of [
    [0, out.L],
    [1, out.R],
  ]) {
    let noise = Float32Array.from({ length: out.n }, () => rnd() * 2 - 1);
    noise = onePole(onePole(noise, 400, "high", out.period), 2400, "low", out.period);
    noise = onePole(noise, 2400, "low", out.period);
    for (let i = 0; i < out.n; i++) {
      const t = i / SR;
      const swell = 0.55 + 0.45 * Math.sin(2 * Math.PI * swellRate * t + channel * 0.9 - 1.2);
      data[i] += noise[i] * swell * gain;
    }
  }
}

/** A raised-cosine attack, so that nothing clicks. */
const attack = (t, length) => (t >= length ? 1 : 0.5 - 0.5 * Math.cos((Math.PI * t) / length));

/**
 * A singing bowl struck softly: inharmonic modes, each a pair of sines a
 * little apart (the slow beating of a bowl), dying away at their own rates,
 * and the soft knock of the mallet.
 */
function bowl(out, { at, f0, gain, pan = 0, seed = 1 }) {
  const modes = [
    { ratio: 1, amp: 1, tau: 6.5, beat: 0.55 },
    { ratio: 2.76, amp: 0.42, tau: 3.4, beat: 1.3 },
    { ratio: 5.4, amp: 0.16, tau: 1.7, beat: 2.2 },
    { ratio: 8.93, amp: 0.06, tau: 0.8, beat: 3.1 },
  ];
  const length = Math.round(9 * SR);
  const start = Math.round(at * SR);
  const l = Math.cos(((pan + 1) * Math.PI) / 4);
  const r = Math.sin(((pan + 1) * Math.PI) / 4);
  const rnd = random(seed);
  let knock = 0;
  for (let i = 0; i < length; i++) {
    const t = i / SR;
    let s = 0;
    for (const m of modes) {
      const f = f0 * m.ratio;
      const env = Math.exp(-t / m.tau);
      s +=
        m.amp *
        env *
        0.5 *
        (Math.sin(2 * Math.PI * f * t) + Math.sin(2 * Math.PI * (f + m.beat) * t + 0.6));
    }
    // The mallet: a few milliseconds of soft, dark noise.
    knock = 0.06 * (rnd() * 2 - 1) + 0.94 * knock;
    s += t < 0.05 ? knock * 2.2 * Math.exp(-t / 0.012) : 0;
    const x = s * attack(t, 0.012) * gain;
    out.add(start + i, x * l, x * r);
  }
}

/** A soft chime: a bell-like tone, quick to fade. */
function chime(out, { at, f0, gain, pan = 0 }) {
  const partials = [
    { ratio: 1, amp: 1, tau: 2.6 },
    { ratio: 2.0, amp: 0.3, tau: 1.3 },
    { ratio: 3.01, amp: 0.12, tau: 0.7 },
    { ratio: 4.18, amp: 0.05, tau: 0.35 },
  ];
  const length = Math.round(5 * SR);
  const start = Math.round(at * SR);
  const l = Math.cos(((pan + 1) * Math.PI) / 4);
  const r = Math.sin(((pan + 1) * Math.PI) / 4);
  for (let i = 0; i < length; i++) {
    const t = i / SR;
    let s = 0;
    for (const p of partials)
      s += p.amp * Math.exp(-t / p.tau) * Math.sin(2 * Math.PI * f0 * p.ratio * t);
    const x = s * attack(t, 0.006) * gain;
    out.add(start + i, x * l, x * r);
  }
}

/**
 * A small reverb in the manner of Freeverb: eight damped combs and four
 * allpasses a channel, the right one a little longer. A circular input is
 * run three times and the last is kept, so that the tail wraps round.
 */
function reverb(input, { room = 0.86, damp = 0.25, circular }) {
  const combs = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
  const allpasses = [556, 441, 341, 225];
  const scale = SR / 44_100;
  const run = (x, spread) => {
    const n = x.length;
    const passes = circular ? 3 : 1;
    const y = new Float32Array(n);
    const cb = combs.map((d) => ({
      buf: new Float32Array(Math.round((d + spread) * scale)),
      i: 0,
      low: 0,
    }));
    const ap = allpasses.map((d) => ({
      buf: new Float32Array(Math.round((d + spread) * scale)),
      i: 0,
    }));
    for (let pass = 0; pass < passes; pass++) {
      for (let i = 0; i < n; i++) {
        const sIn = x[i] * 0.015;
        let s = 0;
        for (const c of cb) {
          const out = c.buf[c.i];
          c.low = out * (1 - damp) + c.low * damp;
          c.buf[c.i] = sIn + c.low * room;
          c.i = (c.i + 1) % c.buf.length;
          s += out;
        }
        for (const a of ap) {
          const b = a.buf[a.i];
          a.buf[a.i] = s + b * 0.5;
          a.i = (a.i + 1) % a.buf.length;
          s = b - s;
        }
        if (pass === passes - 1) y[i] = s;
      }
    }
    return y;
  };
  return { L: run(input.L, 0), R: run(input.R, 23) };
}

// --- Mixing and writing ---------------------------------------------------------------

function mix(n, layers) {
  const L = new Float32Array(n);
  const R = new Float32Array(n);
  for (const { L: l, R: r, gain = 1 } of layers) {
    for (let i = 0; i < n; i++) {
      L[i] += l[i] * gain;
      R[i] += r[i] * gain;
    }
  }
  return { L, R };
}

function fades({ L, R }, fadeIn, fadeOut) {
  const n = L.length;
  for (let i = 0; i < n; i++) {
    const t = i / SR;
    const end = (n - 1 - i) / SR;
    const g = Math.min(1, attack(t, fadeIn), attack(end, fadeOut));
    L[i] *= g;
    R[i] *= g;
  }
}

function wav({ L, R }, gain, bits) {
  const n = L.length;
  const bytes = bits / 8;
  const data = Buffer.alloc(n * 2 * bytes);
  let peak = 0;
  for (let i = 0; i < n; i++) {
    for (const [c, ch] of [
      [0, L],
      [1, R],
    ]) {
      const v = Math.max(-1, Math.min(1, ch[i] * gain));
      peak = Math.max(peak, Math.abs(v));
      const offset = (i * 2 + c) * bytes;
      if (bits === 32) data.writeFloatLE(v, offset);
      else data.writeIntLE(Math.round(v * 8_388_607), offset, 3);
    }
  }
  const header = Buffer.alloc(44);
  header.write("RIFF", 0);
  header.writeUInt32LE(36 + data.length, 4);
  header.write("WAVEfmt ", 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(bits === 32 ? 3 : 1, 20);
  header.writeUInt16LE(2, 22);
  header.writeUInt32LE(SR, 24);
  header.writeUInt32LE(SR * 2 * bytes, 28);
  header.writeUInt16LE(2 * bytes, 32);
  header.writeUInt16LE(bits, 34);
  header.write("data", 36);
  header.writeUInt32LE(data.length, 40);
  return { buffer: Buffer.concat([header, data]), peak };
}

/** Integrated loudness and true peak, from the summary of ffmpeg's ebur128 filter. */
function loudness(file) {
  const result = spawnSync(
    "ffmpeg",
    ["-hide_banner", "-nostats", "-i", file, "-af", "ebur128=peak=true", "-f", "null", "-"],
    { encoding: "utf8" },
  );
  if (result.status !== 0) throw new Error(`ffmpeg could not measure ${file}: ${result.stderr}`);
  const summary = result.stderr.slice(result.stderr.lastIndexOf("Summary:"));
  const integrated = Number(/I:\s+(-?[\d.]+) LUFS/.exec(summary)?.[1]);
  const truePeak = Number(/Peak:\s+(-?[\d.]+) dBFS/.exec(summary)?.[1]);
  return { integrated, truePeak };
}

/** Writes `signal` to `name`.wav at TARGET_LUFS, as 24-bit PCM. */
function write(name, signal) {
  const dir = join(tmpdir(), `termx-promo-audio-${String(process.pid)}`);
  mkdirSync(dir, { recursive: true });
  const probe = join(dir, `${name}.wav`);
  writeFileSync(probe, wav(signal, 1, 32).buffer);
  const before = loudness(probe);
  const gain = 10 ** ((TARGET_LUFS - before.integrated) / 20);
  const { buffer, peak } = wav(signal, gain, 24);
  if (peak >= 0.999) throw new Error(`${name} clips at ${TARGET_LUFS} LUFS`);
  const file = join(OUT, `${name}.wav`);
  writeFileSync(file, buffer);
  const after = loudness(file);
  rmSync(dir, { recursive: true, force: true });
  console.log(
    `${name}.wav  ${(signal.L.length / SR).toFixed(2)} s  ${after.integrated.toFixed(1)} LUFS  true peak ${after.truePeak.toFixed(1)} dBTP`,
  );
}

// --- The pieces -------------------------------------------------------------------

/**
 * A bed (pad and air) with strikes on it, wet and dry. `events` are
 * [seconds, kind]: "bowl-high" (the island appears), "bowl-low" (allowed),
 * "chime" (done), "tick" (a single soft chime), "swell" (a soft low bowl, for
 * the end card).
 */
function piece({ seconds, loop, events }) {
  const n = Math.round(seconds * SR);
  const bed = track(n, loop);
  pad(bed, { gain: 0.05, seconds: loop ? seconds : 0 });
  air(bed, { gain: 0.012, seed: 7 });
  const strikes = track(n, loop);
  for (const [i, [at, kind]] of events.entries()) {
    if (kind === "bowl-high")
      bowl(strikes, { at, f0: hz(NOTE.A4), gain: 0.16, pan: 0.2, seed: i + 1 });
    if (kind === "bowl-low")
      bowl(strikes, { at, f0: hz(NOTE.D4), gain: 0.15, pan: -0.15, seed: i + 1 });
    if (kind === "swell") bowl(strikes, { at, f0: hz(NOTE.D3), gain: 0.2, pan: 0, seed: i + 1 });
    if (kind === "chime") {
      chime(strikes, { at, f0: hz(NOTE.Fs5), gain: 0.07, pan: 0.3 });
      chime(strikes, { at: at + 0.16, f0: hz(NOTE.A5), gain: 0.06, pan: -0.25 });
      chime(strikes, { at: at + 0.34, f0: hz(NOTE.D6), gain: 0.035, pan: 0.05 });
    }
    if (kind === "tick") chime(strikes, { at, f0: hz(NOTE.D5), gain: 0.03, pan: 0.15 });
  }
  const wetStrikes = reverb(strikes, { room: 0.88, damp: 0.3, circular: loop });
  const wetBed = reverb(bed, { room: 0.8, damp: 0.4, circular: loop });
  const signal = mix(n, [
    { ...bed, gain: 0.85 },
    { ...wetBed, gain: 0.5 },
    { ...strikes, gain: 0.75 },
    { ...wetStrikes, gain: 0.9 },
  ]);
  return signal;
}

mkdirSync(OUT, { recursive: true });

const L = timeline.loop;
write(
  "loop",
  piece({
    seconds: L.seconds,
    loop: true,
    events: [
      [L.asks, "bowl-high"],
      [L.allowed, "bowl-low"],
      [L.done, "chime"],
    ],
  }),
);

if (timeline.promo) {
  const P = timeline.promo;
  const promo = piece({ seconds: P.seconds, loop: false, events: P.sounds });
  fades(promo, 2.5, 3.5);
  write("promo", promo);
}
