// The settings of `remotion render` and `remotion studio` for the promo
// videos. render.mjs passes the codec settings of each output itself.
import { Config } from "@remotion/cli/config";

Config.setEntryPoint("src/index.ts");
// PNG frames: no JPEG blocks in the dark gradients before the encoder sees them.
Config.setVideoImageFormat("png");
// Big frames (3x captures under several blurred copies): fewer at a time.
Config.setConcurrency(4);
Config.setChromiumOpenGlRenderer("angle");
