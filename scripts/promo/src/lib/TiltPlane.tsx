// The window on a plane in 3D, seen by a camera, with a tilt-shift depth of
// field: the plane is drawn once sharp, then again in copies blurred more
// and more, each masked to the parts of the plane further from the line in
// focus. The masks are in the coordinates of the plane, so the band in focus
// follows its rows however it is turned; the blur is in those of the screen.
import type { ReactNode } from "react";
import { AbsoluteFill } from "remotion";

export interface Camera {
  /** The point of the plane at the centre of the picture, in CSS pixels of the desktop. */
  x: number;
  y: number;
  /** Output pixels per CSS pixel, at that point. */
  k: number;
  /** Degrees: the plane tipped back, turned in the picture, turned sideways. */
  rotateX: number;
  rotateZ: number;
  rotateY?: number;
  /** Pixels towards the camera (a dolly). */
  z?: number;
  perspective?: number;
}

export interface Focus {
  /** The line in focus, as a y of the plane, in CSS pixels. */
  y: number;
  /** Half the depth of the sharp band, in CSS pixels of the plane. */
  band: number;
  /** How far beyond the band the blur reaches its most. */
  falloff: number;
  /** The most blur, in output pixels. */
  max: number;
}

const LAYERS = 4;

function maskFor(focus: Focus, k: number, i: number, height: number): string {
  // Layer i (1…LAYERS) is opaque from `full` away from the line, clear within `start`.
  const start = focus.band + (focus.falloff * (i - 1)) / LAYERS;
  const full = focus.band + (focus.falloff * i) / LAYERS;
  const y = focus.y * k;
  const px = (v: number) => `${String(Math.max(-1e5, Math.min(height + 1e5, v)))}px`;
  return `linear-gradient(to bottom, #000 ${px(y - full * k)}, transparent ${px(
    y - start * k,
  )}, transparent ${px(y + start * k)}, #000 ${px(y + full * k)})`;
}

export function TiltPlane({
  camera,
  focus,
  plane,
  children,
}: {
  camera: Camera;
  focus: Focus | null;
  /** The size of the plane, in CSS pixels of the desktop. */
  plane: { width: number; height: number };
  /** What is on the plane, at `k` output pixels per CSS pixel. */
  children: (k: number) => ReactNode;
}) {
  const { k } = camera;
  const transform = [
    `translateZ(${String(camera.z ?? 0)}px)`,
    `rotateX(${String(camera.rotateX)}deg)`,
    `rotateY(${String(camera.rotateY ?? 0)}deg)`,
    `rotateZ(${String(camera.rotateZ)}deg)`,
    `translate(${String(-camera.x * k)}px, ${String(-camera.y * k)}px)`,
  ].join(" ");
  const width = plane.width * k;
  const height = plane.height * k;

  const layer = (mask: string | null) => (
    <AbsoluteFill style={{ perspective: camera.perspective ?? 1800, perspectiveOrigin: "50% 50%" }}>
      <div
        style={{
          position: "absolute",
          left: "50%",
          top: "50%",
          width: 0,
          height: 0,
          transformStyle: "preserve-3d",
          transformOrigin: "0 0",
          transform,
        }}
      >
        <div
          style={{
            position: "absolute",
            left: 0,
            top: 0,
            width,
            height,
            overflow: "hidden",
            ...(mask ? { maskImage: mask, WebkitMaskImage: mask } : {}),
          }}
        >
          {children(k)}
        </div>
      </div>
    </AbsoluteFill>
  );

  return (
    <AbsoluteFill>
      {layer(null)}
      {focus &&
        focus.max > 0.05 &&
        Array.from({ length: LAYERS }, (_, n) => {
          const i = n + 1;
          const blur = focus.max * Math.pow(i / LAYERS, 1.4);
          return (
            <AbsoluteFill key={i} style={{ filter: `blur(${blur.toFixed(2)}px)` }}>
              {layer(maskFor(focus, k, i, height))}
            </AbsoluteFill>
          );
        })}
    </AbsoluteFill>
  );
}
