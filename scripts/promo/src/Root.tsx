// The compositions of the promo videos. render.mjs renders them; `pnpm
// studio` shows them.
import { Composition } from "remotion";

import { LOOP, Loop } from "./Loop";
import { Promo } from "./Promo";
import timeline from "./timeline.json";

const loopFrames = Math.round(LOOP.seconds * LOOP.fps);

export function Root() {
  return (
    <>
      <Composition
        id="Loop16x9"
        component={Loop}
        durationInFrames={loopFrames}
        fps={LOOP.fps}
        width={1920}
        height={1080}
        defaultProps={{ sound: false }}
      />
      <Composition
        id="Loop16x10"
        component={Loop}
        durationInFrames={loopFrames}
        fps={LOOP.fps}
        width={1920}
        height={1200}
        defaultProps={{ sound: false }}
      />
      <Composition
        id="Promo16x9"
        component={Promo}
        durationInFrames={Math.round(timeline.promo.seconds * timeline.fps)}
        fps={timeline.fps}
        width={1920}
        height={1080}
      />
    </>
  );
}
