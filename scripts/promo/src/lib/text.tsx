// The words of the 40 s piece: a caption at the lower left and key caps at
// the lower right, both drawn by the video (sharp at any camera angle),
// drifting in on a spring and fading out.
import { loadFont } from "@remotion/google-fonts/Inter";
import { interpolate, spring, useCurrentFrame, useVideoConfig } from "remotion";

export const { fontFamily: inter } = loadFont("normal", {
  weights: ["500", "600", "700"],
  subsets: ["latin"],
});

/** 0 → 1 on a spring from `from` seconds, back to 0 over the 0.4 s before `to`. */
function useShown(from: number, to: number) {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const enter = spring({
    frame: frame - from * fps,
    fps,
    config: { stiffness: 90, damping: 20, mass: 1 },
  });
  const leave = interpolate(frame, [(to - 0.4) * fps, to * fps], [1, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  return { enter, opacity: Math.min(1, enter) * leave };
}

export function Caption({ text, from, to }: { text: string; from: number; to: number }) {
  const { enter, opacity } = useShown(from, to);
  const { height } = useVideoConfig();
  return (
    <>
      {/* A soft shade behind the words, so that they read over any picture. */}
      <div
        style={{
          position: "absolute",
          left: -200,
          bottom: -160,
          width: 1500,
          height: 520,
          background:
            "radial-gradient(closest-side, rgb(6 7 9 / 72%), rgb(6 7 9 / 40%) 55%, transparent)",
          opacity: Math.min(1, opacity * 1.2),
        }}
      />
      <div
        style={{
          position: "absolute",
          left: 120,
          bottom: height * 0.11,
          fontFamily: inter,
          fontWeight: 600,
          fontSize: 56,
          letterSpacing: "-0.015em",
          lineHeight: 1.1,
          color: "#f5f5f7",
          textShadow: "0 2px 28px rgb(0 0 0 / 55%), 0 1px 3px rgb(0 0 0 / 40%)",
          opacity,
          translate: `0 ${String((1 - enter) * 24)}px`,
          filter: `blur(${String(Math.max(0, (1 - enter) * 6))}px)`,
          whiteSpace: "nowrap",
        }}
      >
        {text}
      </div>
    </>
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
  const { enter, opacity } = useShown(from, to);
  const { height } = useVideoConfig();
  return (
    <div
      style={{
        position: "absolute",
        right: 120,
        bottom: height * 0.11 + 4,
        display: "flex",
        alignItems: "center",
        gap: 10,
        padding: "12px 18px",
        borderRadius: 20,
        background: "rgb(28 28 32 / 72%)",
        backdropFilter: "blur(24px) saturate(160%)",
        boxShadow: "0 0 0 1px rgb(255 255 255 / 14%), 0 16px 40px rgb(0 0 0 / 45%)",
        fontFamily: inter,
        color: "#f5f5f7",
        opacity,
        translate: `0 ${String((1 - enter) * 20)}px`,
        scale: String(0.96 + 0.04 * Math.min(1, enter)),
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
