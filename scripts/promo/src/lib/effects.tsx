// The finish over every picture: a soft vignette and a fine grain (which
// also keeps the dark gradients from banding once encoded).
import { AbsoluteFill, useCurrentFrame } from "remotion";

export function Vignette({ strength = 0.62 }: { strength?: number }) {
  return (
    <AbsoluteFill
      style={{
        pointerEvents: "none",
        background: `radial-gradient(ellipse 75% 70% at 50% 46%, transparent 45%, rgb(5 6 8 / ${String(
          strength * 0.55,
        )}) 78%, rgb(5 6 8 / ${String(strength)}) 100%)`,
      }}
    />
  );
}

/** A still grain that changes with each frame, from a few tiles of noise. */
export function Grain({ opacity = 0.05 }: { opacity?: number }) {
  const frame = useCurrentFrame();
  const seed = frame % 6;
  return (
    <AbsoluteFill style={{ pointerEvents: "none", opacity, mixBlendMode: "overlay" }}>
      <svg width="100%" height="100%" xmlns="http://www.w3.org/2000/svg">
        <filter id={`grain-${String(seed)}`}>
          <feTurbulence
            type="fractalNoise"
            baseFrequency="0.9"
            numOctaves="2"
            seed={seed}
            stitchTiles="stitch"
          />
          <feColorMatrix type="saturate" values="0" />
        </filter>
        <rect width="100%" height="100%" filter={`url(#grain-${String(seed)})`} />
      </svg>
    </AbsoluteFill>
  );
}

/** The dark room around the plane: charcoal, lit faintly from above. */
export function Room() {
  return (
    <AbsoluteFill
      style={{
        background:
          "radial-gradient(ellipse 90% 70% at 40% 20%, #1c1d21 0%, #0d0e10 55%, #08090a 100%)",
      }}
    />
  );
}
