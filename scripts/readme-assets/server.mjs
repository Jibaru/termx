// Serves the termx frontend with the demo harness in place of Tauri, using
// the Vite of apps/desktop and its configuration.
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";

const here = fileURLToPath(new URL(".", import.meta.url));
const desktop = fileURLToPath(new URL("../../apps/desktop/", import.meta.url));
const demoHtml = fileURLToPath(new URL("./demo/index.html", import.meta.url));
const frameHtml = fileURLToPath(new URL("./demo/frame.html", import.meta.url));

/** Starts the server and resolves with its URL and how to stop it. */
export async function startDemoServer() {
  const require = createRequire(`${desktop}package.json`);
  const { createServer } = await import(pathToFileURL(require.resolve("vite")).href);
  const server = await createServer({
    root: desktop,
    configFile: `${desktop}vite.config.ts`,
    logLevel: "warn",
    server: { port: 0, strictPort: false, host: "127.0.0.1" },
    plugins: [
      {
        name: "termx-readme-demo",
        configureServer(vite) {
          vite.middlewares.use(async (req, res, next) => {
            const path = req.url?.split("?")[0];
            if (path === "/frame.html") {
              // The macOS desktop and window the demo is shown in: plain HTML.
              res.setHeader("Content-Type", "text/html");
              res.end(readFileSync(frameHtml, "utf8"));
              return;
            }
            if (path !== "/demo.html") return next();
            // Scripts of the page resolve next to it, in this folder.
            const html = readFileSync(demoHtml, "utf8").replace(
              "./harness.ts",
              `/@fs${here}demo/harness.ts`,
            );
            res.setHeader("Content-Type", "text/html");
            res.end(await vite.transformIndexHtml("/demo.html", html));
          });
        },
      },
    ],
  });
  await server.listen();
  const address = server.httpServer.address();
  return {
    url: `http://127.0.0.1:${String(address.port)}/frame.html`,
    close: () => server.close(),
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { url } = await startDemoServer();
  console.log(`The demo runs at ${url}`);
}
