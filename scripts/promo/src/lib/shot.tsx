// A captured shot (see capture/): its frames, as images, and meta.json.
import { useEffect, useState } from "react";
import { cancelRender, continueRender, delayRender, Img, staticFile } from "remotion";

export interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ShotMeta {
  name: string;
  fps: number;
  frames: number;
  /** Device pixels per CSS pixel of the frames. */
  scale: number;
  /** The desktop, in CSS pixels: the size of every frame. */
  viewport: { width: number; height: number };
  /** Where the window of termx is on the desktop. */
  window: Box;
  marks: Record<string, Record<string, Box | null>>;
}

const cache = new Map<string, Promise<ShotMeta>>();

function loadMeta(name: string): Promise<ShotMeta> {
  let meta = cache.get(name);
  if (!meta) {
    meta = fetch(staticFile(`captures/${name}/meta.json`)).then((r) => {
      if (!r.ok) throw new Error(`no capture of ${name}: run \`pnpm capture ${name}\``);
      return r.json() as Promise<ShotMeta>;
    });
    cache.set(name, meta);
  }
  return meta;
}

/** The meta.json of a shot, once loaded (rendering waits for it). */
export function useShot(name: string): ShotMeta | null {
  const [meta, setMeta] = useState<ShotMeta | null>(null);
  const [handle] = useState(() => delayRender(`meta of ${name}`));
  useEffect(() => {
    loadMeta(name)
      .then((m) => {
        setMeta(m);
        continueRender(handle);
      })
      .catch((error: unknown) => {
        cancelRender(error);
      });
  }, [name, handle]);
  return meta;
}

export const frameSrc = (name: string, frame: number) =>
  staticFile(`captures/${name}/${String(frame).padStart(5, "0")}.jpg`);

/**
 * Frame `frame` of a shot, at `k` output pixels per CSS pixel of the
 * desktop; `over`, another frame drawn on it at `overOpacity` (a dissolve).
 */
export function ShotImage({
  meta,
  frame,
  k,
  over,
  overOpacity = 0,
  overClip,
}: {
  meta: ShotMeta;
  frame: number;
  k: number;
  over?: number;
  overOpacity?: number;
  /** Only this part of `over` is drawn (CSS pixels of the desktop). */
  overClip?: Box;
}) {
  const clamp = (f: number) => Math.max(0, Math.min(meta.frames - 1, Math.round(f)));
  const style = {
    position: "absolute",
    left: 0,
    top: 0,
    width: meta.viewport.width * k,
    height: meta.viewport.height * k,
  } as const;
  return (
    <>
      <Img src={frameSrc(meta.name, clamp(frame))} style={style} />
      {over !== undefined && overOpacity > 0 && (
        <Img
          src={frameSrc(meta.name, clamp(over))}
          style={{
            ...style,
            opacity: overOpacity,
            ...(overClip
              ? {
                  clipPath: `inset(${String(overClip.y * k)}px ${String(
                    (meta.viewport.width - overClip.x - overClip.width) * k,
                  )}px ${String((meta.viewport.height - overClip.y - overClip.height) * k)}px ${String(
                    overClip.x * k,
                  )}px)`,
                }
              : {}),
          }}
        />
      )}
    </>
  );
}
