// The words of the 40 s piece, in the manner of Apple's product films: a few
// short headlines, faded up quietly where the picture rests, and key caps at
// the lower right. All drawn by the video, sharp at any angle.
import { loadFont } from "@remotion/google-fonts/Inter";
import { Easing, interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";

const { fontFamily: inter } = loadFont("normal", {
  weights: ["400", "500", "600", "700"],
  subsets: ["latin"],
});

/**
 * The system font of macOS (SF Pro, Display at large sizes) where the video
 * is rendered on a Mac, as the window of termx uses; Inter elsewhere.
 */
export const display = `-apple-system, BlinkMacSystemFont, "SF Pro Display", ${inter}, sans-serif`;
export const text = `-apple-system, BlinkMacSystemFont, "SF Pro Text", ${inter}, sans-serif`;

export interface Headline {
  text: string;
  from: number;
  to: number;
  /** Where the headline sits, as a fraction of the height (its centre). */
  y?: number;
}

const EXIT = 0.28;

/** Rising into place from a light blur, `delay` seconds after `from`; gone quickly before `to`. */
function useReveal(from: number, to: number, delay: number, rise = 14) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = spring({
    frame: frame - (from + delay) * fps,
    fps,
    config: { stiffness: 120, damping: 26, mass: 1 },
  });
  const exit = interpolate(frame, [(to - EXIT) * fps, to * fps], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
    easing: Easing.in(Easing.quad),
  });
  const shown = Math.min(1, enter);
  return {
    opacity: shown * (1 - exit),
    translate: `0 ${String((1 - enter) * rise - exit * 6)}px`,
    filter: `blur(${String(Math.max(0, (1 - shown) * 6 + exit * 3))}px)`,
  };
}

/**
 * A headline: one short line, quietly faded up over the picture. The
 * picture is never dimmed; only a soft shade right behind the words keeps
 * them readable.
 */
export function HeadlineView({ text: words, from, to, y = 0.5 }: Headline) {
  const frame = useCurrentFrame();
  const { fps, height } = useVideoConfig();
  const style = useReveal(from, to, 0);
  if (frame < (from - 0.1) * fps || frame > to * fps) return null;
  return (
    <div
      style={{
        position: "absolute",
        left: 0,
        right: 0,
        top: height * y,
        translate: "0 -50%",
        display: "grid",
        placeItems: "center",
      }}
    >
      <div
        style={{
          position: "absolute",
          width: 1500,
          height: 300,
          background:
            "radial-gradient(closest-side, rgb(5 6 8 / 62%), rgb(5 6 8 / 30%) 55%, transparent)",
          opacity: style.opacity,
        }}
      />
      <div
        style={{
          position: "relative",
          fontFamily: display,
          fontWeight: 700,
          fontSize: 80,
          lineHeight: 1.05,
          letterSpacing: "-0.02em",
          whiteSpace: "nowrap",
          backgroundImage: "linear-gradient(180deg, #ffffff 30%, #dcdce3 100%)",
          WebkitBackgroundClip: "text",
          backgroundClip: "text",
          color: "transparent",
          ...style,
        }}
      >
        {words}
      </div>
    </div>
  );
}

export function KeyCaps({
  caps,
  label,
  from,
  to,
}: {
  caps: string[];
  label: string;
  from: number;
  to: number;
}) {
  const style = useReveal(from, to, 0);
  const { height } = useVideoConfig();
  return (
    <div
      style={{
        position: "absolute",
        right: 110,
        bottom: height * 0.09,
        display: "flex",
        alignItems: "center",
        gap: 10,
        padding: "12px 18px",
        borderRadius: 20,
        background: "rgb(28 28 32 / 72%)",
        backdropFilter: "blur(24px) saturate(160%)",
        boxShadow: "0 0 0 1px rgb(255 255 255 / 14%), 0 16px 40px rgb(0 0 0 / 45%)",
        fontFamily: text,
        color: "#f5f5f7",
        ...style,
      }}
    >
      {caps.map((cap) => (
        <span
          key={cap}
          style={{
            minWidth: 50,
            height: 50,
            padding: "0 12px",
            display: "grid",
            placeItems: "center",
            borderRadius: 12,
            fontSize: 26,
            fontWeight: 500,
            background: "linear-gradient(180deg, rgb(255 255 255 / 18%), rgb(255 255 255 / 9%))",
            boxShadow:
              "inset 0 0 0 1px rgb(255 255 255 / 22%), inset 0 -2px 0 rgb(0 0 0 / 25%), 0 2px 0 rgb(0 0 0 / 35%)",
          }}
        >
          {cap}
        </span>
      ))}
      <span
        style={{ marginLeft: 8, fontSize: 24, fontWeight: 500, color: "rgb(245 245 247 / 78%)" }}
      >
        {label}
      </span>
    </div>
  );
}
