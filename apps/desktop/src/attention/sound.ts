import doneUrl from "../assets/sounds/done.wav";
import errorUrl from "../assets/sounds/error.wav";
import waitingUrl from "../assets/sounds/waiting.wav";
import type { AlertKind } from "./alertPrefs";

/**
 * The short sounds of the alerts, built into termx: three tones written by
 * `scripts/sounds/generate.mjs`, so their licence is that of termx.
 */

const URLS: Record<AlertKind, string> = { waiting: waitingUrl, done: doneUrl, error: errorUrl };

/** Plays a sound: `kind`, at `volume` (0 to 100). */
export type SoundPlayer = (kind: AlertKind, volume: number) => void;

/**
 * Plays the sound of `kind` in the window. A webview that cannot play it
 * (no codec, no audio device, autoplay refused) stays silent.
 */
export const playSound: SoundPlayer = (kind, volume) => {
  if (typeof Audio === "undefined" || volume <= 0) return;
  try {
    const audio = new Audio(URLS[kind]);
    audio.volume = Math.min(1, Math.max(0, volume / 100));
    audio.play().catch(silent);
  } catch {
    silent();
  }
};

/** A sound that cannot play is not worth reporting. */
function silent(): void {
  // Nothing to do.
}
