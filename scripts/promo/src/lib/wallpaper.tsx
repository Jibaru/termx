// The wallpaper of the hero scene: the same soft light over a deep field as
// the demo desktop (../../readme-assets/demo/frame.html), drawn at the size
// of the picture, so that the glass of the sidebar shows what is around it.
import { AbsoluteFill } from "remotion";

export function Wallpaper({ drift = 0 }: { drift?: number }) {
  const d = drift * 4;
  return (
    <AbsoluteFill
      style={{
        background: [
          `radial-gradient(42% 55% at ${String(8 + d)}% 12%, #6a4bc4 0%, transparent 70%)`,
          `radial-gradient(38% 50% at ${String(95 - d)}% 6%, #1d7f96 0%, transparent 70%)`,
          `radial-gradient(55% 60% at ${String(70 - d)}% 105%, #8a3a5e 0%, transparent 70%)`,
          `radial-gradient(40% 45% at ${String(18 + d)}% 92%, #23407e 0%, transparent 70%)`,
          "linear-gradient(160deg, #1b1533 0%, #0c1020 55%, #160f1f 100%)",
        ].join(", "),
      }}
    />
  );
}
