import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { ErrorBoundary } from "./components/ErrorBoundary";
import { installGlobalErrorHandlers } from "./lib/errorReporting";
import { detectPlatform } from "./lib/platform";
import { installWindowAppearance } from "./lib/windowAppearance";
import { sessionStore } from "./terminal/sessionStore";
import { installE2eHook } from "./test/e2eHook";
import { loadFonts } from "./theme/fonts";
import "./theme/fonts.css";
import "./styles.css";
import "./styles/glyphs.css";
import "./styles/toolbar.css";
import "./styles/dialogs.css";
// After styles.css, so that its rules win at equal specificity.
import "./styles/window.css";

const container = document.getElementById("root");
if (!container) {
  throw new Error("Root element #root not found");
}

// Before the first render, so that errors during startup are recorded too.
installGlobalErrorHandlers();

// Does nothing outside the builds made for the end-to-end suite.
installE2eHook(sessionStore);

// The fonts of the window and of the terminal depend on the platform
// (`theme/fonts.ts`): `styles.css` picks them by this attribute.
const platform = detectPlatform();
document.documentElement.dataset.platform = platform;
// The other attributes of the root element the stylesheet follows: the
// title bar, the material behind the sidebar and the active window.
installWindowAppearance({ platform });

// The terminals open with the first render: the bundled fonts are loaded
// before it, so that xterm.js measures its cells with them.
void loadFonts(platform).then(() => {
  createRoot(container).render(
    <StrictMode>
      <ErrorBoundary>
        <App />
      </ErrorBoundary>
    </StrictMode>,
  );
});
