// The 15.6 s loop: one locked-off shot of the sidebar on a steep plane. A
// session of acme-api takes a new task, asks for permission (the island
// springs in and the focus racks to it), is allowed, works and finishes;
// the last second dissolves into the frames captured before the first, so
// that the end meets the start.
import { Audio } from "@remotion/media";
import {
  AbsoluteFill,
  Easing,
  interpolate,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";

import { Grain, Room, Vignette } from "./lib/effects";
import timeline from "./timeline.json";
import { ShotImage, useShot } from "./lib/shot";
import { TiltPlane } from "./lib/TiltPlane";

/** The times of the loop, shared with capture/shots.mjs and audio/synth.mjs. */
export const LOOP = { fps: timeline.fps, ...timeline.loop };

/** The y of the row that asks, and of the island, on the desktop (meta.json marks). */
const ROW_Y = 256;
const ISLAND_Y = 66;
/** Around the island (476,52 432×28), where it fades out once answered. */
const ISLAND_BOX = { x: 466, y: 46, width: 452, height: 40 };

export function Loop({ sound }: { sound: boolean }) {
  const frame = useCurrentFrame();
  const { fps, durationInFrames, width, height } = useVideoConfig();
  const meta = useShot("loop");
  if (!meta) return null;

  const pre = Math.round(LOOP.preroll * fps);
  const blend = pre;
  // The last second dissolves into the pre-roll, which ends where frame 0 starts.
  const tail = frame - (durationInFrames - blend);
  const loopOver = tail >= 0 ? frame - durationInFrames + pre : undefined;
  const loopOpacity =
    tail >= 0 ? interpolate(tail + 1, [0, blend], [0, 1], { easing: Easing.inOut(Easing.sin) }) : 0;
  // The island leaves at once when the permission is answered: fade it.
  const allowed = Math.round(LOOP.allowed * fps);
  const sinceAllowed = frame - allowed;
  const islandFade = sinceAllowed >= 0 && sinceAllowed < 9 ? 1 - (sinceAllowed + 1) / 9 : 0;

  const t = frame / fps;
  // Rack focus: to the island when it appears, back to the row as it is answered.
  const toIsland = interpolate(t, [LOOP.asks + 0.25, LOOP.asks + 1.15], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
    easing: Easing.bezier(0.45, 0, 0.2, 1),
  });
  const back = interpolate(t, [LOOP.allowed - 0.2, LOOP.allowed + 0.8], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
    easing: Easing.bezier(0.45, 0, 0.2, 1),
  });
  const focusY = ROW_Y + (ISLAND_Y - ROW_Y) * toIsland * (1 - back);

  const wide = width / height > 1.7;
  return (
    <AbsoluteFill>
      <Room />
      <TiltPlane
        plane={meta.viewport}
        camera={{
          x: 290,
          y: 222,
          k: wide ? 2.9 : 3.0,
          rotateX: 47,
          rotateZ: -19,
          perspective: 1450,
        }}
        focus={{ y: focusY, band: 34, falloff: 330, max: 15 }}
      >
        {(k) =>
          loopOver !== undefined ? (
            <ShotImage
              meta={meta}
              frame={frame + pre}
              k={k}
              over={loopOver}
              overOpacity={loopOpacity}
            />
          ) : (
            <ShotImage
              meta={meta}
              frame={frame + pre}
              k={k}
              over={allowed + pre - 1}
              overOpacity={islandFade}
              overClip={ISLAND_BOX}
            />
          )
        }
      </TiltPlane>
      <Vignette />
      <Grain />
      {sound && <Audio src={staticFile("audio/loop.wav")} />}
    </AbsoluteFill>
  );
}
