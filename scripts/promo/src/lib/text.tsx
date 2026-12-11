// The words of the 40 s piece, in the manner of Apple's product films: big
// headlines over the picture, revealed word by word (a fade up, from a blur,
// on a spring) and gone quickly, with the picture dimmed behind them; and
// key caps at the lower right. All drawn by the video, sharp at any angle.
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
  sub?: string;
  from: number;
  to: number;
  /** Where the headline sits, as a fraction of the height (its centre). */
  y?: number;
}

const EXIT = 0.32;

/** How much a headline is on screen at `t` (0…1): what the picture behind is dimmed by. */
export function presence(headlines: Headline[], t: number): number {
  let most = 0;
  for (const { from, to } of headlines) {
    const v = interpolate(t, [from - 0.15, from + 0.45, to - EXIT, to], [0, 1, 1, 0], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
      easing: Easing.inOut(Easing.sin),
    });
    most = Math.max(most, v);
  }
  return most;
}

/** One word (or line) rising into place from a blur, `delay` seconds after the headline starts. */
function useReveal(from: number, to: number, delay: number) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = spring({
    frame: frame - (from + delay) * fps,
    fps,
    config: { stiffness: 140, damping: 22, mass: 0.9 },
  });
  const exit = interpolate(frame, [(to - EXIT) * fps, to * fps], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
    easing: Easing.in(Easing.quad),
  });
  const shown = Math.min(1, enter);
  return {
    opacity: shown * (1 - exit),
    translate: `0 ${String((1 - enter) * 34 - exit * 10)}px`,
    filter: `blur(${String(Math.max(0, (1 - shown) * 12 + exit * 6))}px)`,
  };
}

function Word({
  word,
  from,
  to,
  delay,
}: {
  word: string;
  from: number;
  to: number;
  delay: number;
}) {
  const style = useReveal(from, to, delay);
  return (
    <span style={{ display: "inline-block", whiteSpace: "pre", ...style }}>
      <span
        style={{
          backgroundImage: "linear-gradient(180deg, #ffffff 30%, #d9d9e0 100%)",
          WebkitBackgroundClip: "text",
          backgroundClip: "text",
          color: "transparent",
        }}
      >
        {word}
      </span>
    </span>
  );
}

function Sub({ sub, from, to, delay }: { sub: string; from: number; to: number; delay: number }) {
  const style = useReveal(from, to, delay);
  return (
    <div
      style={{
        marginTop: 26,
        fontFamily: text,
        fontWeight: 400,
        fontSize: 38,
        letterSpacing: "-0.01em",
        color: "rgb(235 235 245 / 68%)",
        ...style,
      }}
    >
      {sub}
    </div>
  );
}

export function HeadlineView({ text: words, sub, from, to, y = 0.5 }: Headline) {
  const frame = useCurrentFrame();
  const { fps, height } = useVideoConfig();
  if (frame < (from - 0.1) * fps || frame > to * fps) return null;
  const list = words.split(" ");
  return (
    <div
      style={{
        position: "absolute",
        left: 0,
        right: 0,
        top: height * y,
        translate: "0 -50%",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        textAlign: "center",
        filter: "drop-shadow(0 4px 30px rgb(0 0 0 / 45%))",
      }}
    >
      <div
        style={{
          fontFamily: display,
          fontWeight: 700,
          fontSize: 108,
          lineHeight: 1.04,
          letterSpacing: "-0.02em",
        }}
      >
        {list.map((word, i) => (
          <Word
            key={`${word}-${String(i)}`}
            word={i < list.length - 1 ? `${word} ` : word}
            from={from}
            to={to}
            delay={i * 0.07}
          />
        ))}
      </div>
      {sub && <Sub sub={sub} from={from} to={to} delay={list.length * 0.07 + 0.12} />}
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
