/**
 * Which URLs the preview may use, and how. Nothing it shows reaches the
 * network: links to the web open in the browser, images only load from the
 * `termx-preview` protocol, which serves the image behind a token.
 */

/** What a URL in a Markdown file is, and so what may be done with it. */
export type UrlKind = "web" | "mail" | "anchor" | "relative" | "blocked";

export function classifyUrl(url: string): UrlKind {
  const trimmed = url.trim();
  if (trimmed === "") return "blocked";
  if (trimmed.startsWith("#")) return "anchor";
  // Scheme-relative URLs reach the network.
  if (trimmed.startsWith("//") || trimmed.startsWith("\\\\")) return "blocked";
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(trimmed)?.[1]?.toLowerCase();
  if (scheme === undefined) return "relative";
  // `C:\x` is a Windows path, not a scheme.
  if (scheme.length === 1) return "relative";
  if (scheme === "http" || scheme === "https") return "web";
  if (scheme === "mailto") return "mail";
  return "blocked";
}

/**
 * The URLs a rendered Markdown file may hold: links to the web, mail,
 * anchors and relative paths. Everything else (`javascript:`, `data:`,
 * `file:`, `vbscript:`...) becomes an empty string.
 */
export function safeUrl(url: string): string {
  return classifyUrl(url) === "blocked" ? "" : url;
}

/**
 * Whether the webview may load an image from `url`: only from the
 * `termx-preview` protocol of the Rust side, which serves the image behind
 * a token and nothing else (`http://termx-preview.localhost/` is how
 * WebView2 on Windows spells it). Never the asset protocol, which serves
 * paths, and never the network.
 */
export function isLocalImageUrl(url: string): boolean {
  return /^(termx-preview:\/\/localhost\/|http:\/\/termx-preview\.localhost\/)[^/]/.test(url);
}
