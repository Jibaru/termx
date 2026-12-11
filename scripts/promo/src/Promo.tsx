// The 40 s piece: what termx does, scene by scene, each a captured shot of
// the real frontend on a moving plane, with a caption. Times come from
// timeline.json (shared with capture/shots.mjs and audio/synth.mjs).
import { Audio } from "@remotion/media";
import {
  AbsoluteFill,
  Img,
  interpolate,
  Sequence,
  spring,
  staticFile,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";

import { Grain, Room, Vignette } from "./lib/effects";
import { keyed } from "./lib/keys";
import { ShotImage, useShot, type ShotMeta } from "./lib/shot";
import { type Headline, HeadlineView, KeyCaps, presence, text } from "./lib/text";
import { type Camera, type Focus, TiltPlane } from "./lib/TiltPlane";
import { Wallpaper } from "./lib/wallpaper";
import timeline from "./timeline.json";

const P = timeline.promo;

function sceneOf(id: string) {
  const at = P.scenes.findIndex((scene) => scene.id === id);
  const scene = P.scenes[at]!;
  const next = P.scenes[at + 1];
  return { start: scene.start, end: next ? next.start + P.overlap : P.seconds, first: at === 0 };
}

/** Fades a scene in over the overlap with the one before. */
function FadeIn({ first, children }: { first: boolean; children: React.ReactNode }) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const opacity = first
    ? 1
    : interpolate(frame, [0, P.overlap * fps], [0, 1], {
        extrapolateLeft: "clamp",
        extrapolateRight: "clamp",
      });
  return <AbsoluteFill style={{ opacity }}>{children}</AbsoluteFill>;
}

/** A captured shot on the plane, its camera and focus keyed in seconds of the scene. */
function Shot({
  name,
  camera,
  focus,
  room = <Room />,
  plate,
}: {
  name: string;
  camera: [number, Camera][];
  focus?: [number, Focus][];
  room?: React.ReactNode;
  /** Draws the shot on the plane itself (the hero clips it to the window). */
  plate?: (meta: ShotMeta, frame: number, k: number) => React.ReactNode;
}) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const meta = useShot(name);
  if (!meta) return null;
  const t = frame / fps;
  return (
    <AbsoluteFill>
      {room}
      <TiltPlane
        plane={meta.viewport}
        camera={keyed(t, camera)}
        focus={focus ? keyed(t, focus) : null}
      >
        {(k) => (plate ? plate(meta, frame, k) : <ShotImage meta={meta} frame={frame} k={k} />)}
      </TiltPlane>
    </AbsoluteFill>
  );
}

// --- The scenes ------------------------------------------------------------------
// Coordinates are CSS pixels of the captured desktop: the window of termx is at
// (40, 40), 1280 × 800; its sidebar at (48, 48), 272 wide (see the marks of
// meta.json, printed by `pnpm capture`).

/** Scenes 1–3: a tilted close-up of the sidebar, a slow dolly, then a push to the island. */
function Overview() {
  const o = P.overview;
  const rows: Camera = { x: 180, y: 245, k: 3.35, rotateX: 48, rotateZ: -20, perspective: 1500 };
  return (
    <Shot
      name="overview"
      camera={[
        [0, { ...rows, z: -120 }],
        [5, { ...rows, z: 0 }],
        [o.asks - 0.2, { ...rows, x: 190, y: 262, z: 70 }],
        [
          o.asks + 1.6,
          { x: 690, y: 96, k: 2.9, rotateX: 34, rotateZ: -10, z: 40, perspective: 1600 },
        ],
        [14.5, { x: 705, y: 94, k: 2.9, rotateX: 32, rotateZ: -9, z: 90, perspective: 1600 }],
      ]}
      focus={[
        [0, { y: 200, band: 60, falloff: 340, max: 14 }],
        [5, { y: 230, band: 60, falloff: 340, max: 14 }],
        [o.asks - 0.2, { y: 262, band: 60, falloff: 340, max: 14 }],
        [o.asks + 1.4, { y: 66, band: 40, falloff: 360, max: 14 }],
      ]}
    />
  );
}

/** Scene 4: a flatter angle on the island and its popover; Allow is clicked. */
function Allow() {
  const a = P.allow;
  const base: Camera = {
    x: 760,
    y: 235,
    k: 1.75,
    rotateX: 18,
    rotateZ: -5,
    rotateY: 4,
    perspective: 2200,
  };
  return (
    <Shot
      name="allow"
      camera={[
        [0, { ...base, z: -60 }],
        [a.allow + 0.3, { ...base, x: 770, y: 245, z: 0 }],
        [6.4, { ...base, x: 690, y: 560, k: 1.6, rotateX: 16, z: 40 }],
      ]}
      focus={[
        [a.allow + 0.3, { y: 240, band: 220, falloff: 500, max: 7 }],
        [6.0, { y: 590, band: 220, falloff: 500, max: 7 }],
      ]}
    />
  );
}

function Dialog({ name, x, y, rotateZ }: { name: string; x: number; y: number; rotateZ: number }) {
  const base: Camera = { x, y, k: 1.45, rotateX: 16, rotateZ, perspective: 2400 };
  return (
    <Shot
      name={name}
      camera={[
        [0, { ...base, z: -50 }],
        [4.4, { ...base, z: 70 }],
      ]}
      focus={[[0, { y, band: 240, falloff: 500, max: 6 }]]}
    />
  );
}

function Hover() {
  const base: Camera = {
    x: 720,
    y: 540,
    k: 2.0,
    rotateX: 12,
    rotateZ: 3,
    rotateY: -10,
    perspective: 2200,
  };
  return (
    <Shot
      name="hover"
      camera={[
        [0, { ...base, z: -40 }],
        [4.9, { ...base, x: 735, z: 80, rotateY: -6 }],
      ]}
      focus={[[0, { y: 540, band: 220, falloff: 500, max: 6 }]]}
    />
  );
}

/** Scene 8: the window over the wallpaper, a slow orbit and light across the glass. */
function Hero() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const t = frame / fps;
  const win = { x: 40, y: 40, width: 1280, height: 800 };
  const glass = { x: 48, y: 48, width: 272, height: 784 };
  const sweep = interpolate(t, [0.8, 3.6], [-0.6, 1.6], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  return (
    <Shot
      name="hero"
      room={<Wallpaper drift={t / 5} />}
      camera={[
        [
          0,
          {
            x: 640,
            y: 520,
            k: 0.98,
            rotateX: 14,
            rotateY: -16,
            rotateZ: -2,
            z: -120,
            perspective: 2600,
          },
        ],
        [
          4.9,
          { x: 660, y: 520, k: 0.98, rotateX: 8, rotateY: 8, rotateZ: 0, z: 40, perspective: 2600 },
        ],
      ]}
      plate={(meta, f, k) => (
        <>
          <div
            style={{
              position: "absolute",
              left: win.x * k,
              top: win.y * k,
              width: win.width * k,
              height: win.height * k,
              borderRadius: 20 * k,
              overflow: "hidden",
              boxShadow: `0 ${String(30 * k)}px ${String(80 * k)}px rgb(0 0 0 / 50%)`,
            }}
          >
            <div style={{ position: "absolute", left: -win.x * k, top: -win.y * k }}>
              <ShotImage meta={meta} frame={f} k={k} />
            </div>
          </div>
          {/* Light passing over the glass of the sidebar. */}
          <div
            style={{
              position: "absolute",
              left: glass.x * k,
              top: glass.y * k,
              width: glass.width * k,
              height: glass.height * k,
              borderRadius: 12 * k,
              overflow: "hidden",
              mixBlendMode: "screen",
            }}
          >
            <div
              style={{
                position: "absolute",
                inset: 0,
                background:
                  "linear-gradient(115deg, transparent 30%, rgb(255 255 255 / 10%) 44%, rgb(255 255 255 / 22%) 50%, rgb(255 255 255 / 10%) 56%, transparent 70%)",
                translate: `${String(sweep * 100)}% 0`,
                width: "160%",
                left: "-30%",
              }}
            />
          </div>
        </>
      )}
    />
  );
}

/** Scene 9: the icon, the name, and where to find it, each rising in from a blur. */
function EndCard() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const at = (s: number) =>
    spring({ frame: frame - s * fps, fps, config: { stiffness: 120, damping: 22, mass: 0.9 } });
  const rise = (p: number, distance: number) => ({
    opacity: Math.min(1, p),
    translate: `0 ${String((1 - p) * distance)}px`,
    filter: `blur(${String(Math.max(0, (1 - Math.min(1, p)) * 10))}px)`,
  });
  const icon = at(0.35);
  const name = at(0.7);
  const line = at(1.15);
  return (
    <AbsoluteFill>
      <Room />
      <AbsoluteFill
        style={{
          background:
            "radial-gradient(42% 48% at 50% 44%, rgb(106 75 196 / 15%) 0%, rgb(29 127 150 / 6%) 45%, transparent 75%)",
        }}
      />
      <AbsoluteFill style={{ display: "grid", placeItems: "center" }}>
        <div style={{ display: "flex", flexDirection: "column", alignItems: "center" }}>
          <Img
            src={staticFile("brand/icon.svg")}
            style={{
              width: 300,
              height: 300,
              ...rise(icon, 24),
              scale: String(0.92 + 0.08 * Math.min(1, icon)),
            }}
          />
          <div
            style={{
              marginTop: 30,
              font: "700 168px/1 ui-monospace, 'SF Mono', Menlo, monospace",
              letterSpacing: "-0.045em",
              backgroundImage: "linear-gradient(180deg, #ffffff 35%, #d9d9e0 100%)",
              WebkitBackgroundClip: "text",
              backgroundClip: "text",
              color: "transparent",
              ...rise(name, 30),
            }}
          >
            termx
          </div>
          <div
            style={{
              marginTop: 30,
              fontFamily: text,
              fontWeight: 400,
              fontSize: 38,
              letterSpacing: "-0.01em",
              color: "rgb(235 235 245 / 66%)",
              ...rise(line, 20),
            }}
          >
            Open source · github.com/Jibaru/termx
          </div>
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
}

const SCENES: Record<string, () => React.ReactNode> = {
  overview: Overview,
  allow: Allow,
  inbox: () => <Dialog name="inbox" x={680} y={364} rotateZ={-5} />,
  palette: () => <Dialog name="palette" x={680} y={290} rotateZ={5} />,
  hover: Hover,
  hero: Hero,
  end: EndCard,
};

const HEADLINES = P.headlines as Headline[];

export function Promo() {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  // While a headline is up, the picture behind dims and softens a little.
  const dim = presence(HEADLINES, frame / fps);
  const inbox = sceneOf("inbox").start;
  const palette = sceneOf("palette").start;
  return (
    <AbsoluteFill style={{ background: "#08090a" }}>
      <AbsoluteFill
        style={{
          filter:
            dim > 0.01
              ? `blur(${(dim * 3.5).toFixed(2)}px) brightness(${(1 - dim * 0.42).toFixed(3)})`
              : undefined,
        }}
      >
        {P.scenes.map(({ id }) => {
          const scene = sceneOf(id);
          const Scene = SCENES[id]!;
          return (
            <Sequence
              key={id}
              name={id}
              from={Math.round(scene.start * fps)}
              durationInFrames={Math.round((scene.end - scene.start) * fps)}
            >
              <FadeIn first={scene.first}>
                <Scene />
              </FadeIn>
            </Sequence>
          );
        })}
      </AbsoluteFill>
      <Vignette strength={0.5} />
      <Grain />
      {HEADLINES.map((headline) => (
        <HeadlineView key={headline.text} {...headline} />
      ))}
      <KeyCaps
        caps={["⇧", "⌘", "I"]}
        label="Activity"
        from={inbox + P.inbox.keys}
        to={inbox + P.inbox.keys + 1.6}
      />
      <KeyCaps
        caps={["⇧", "⌘", "P"]}
        label="Command palette"
        from={palette + P.palette.keys}
        to={palette + P.palette.keys + 1.8}
      />
      <Audio src={staticFile("audio/promo.wav")} />
    </AbsoluteFill>
  );
}
