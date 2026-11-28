import { type ComponentProps, type MouseEvent, useEffect, useState } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";

import { highlightLines } from "./highlight";
import { classifyUrl, safeUrl } from "./urls";

/**
 * A Markdown file, rendered, with react-markdown and GitHub's extensions
 * (tables, task lists, strikethrough, autolinks). Loaded the first time a
 * Markdown file is previewed.
 *
 * It renders to React elements, never to HTML: raw HTML in the file is
 * dropped (`skipHtml`), so no script, iframe, style or event handler of
 * the file reaches the page. Links and images are filtered too:
 *
 * - A link to the web opens in the browser; a relative link opens in the
 *   preview; anything else (`javascript:`, `data:`, `file:`...) is plain
 *   text.
 * - No image is fetched from the network. A remote image shows a
 *   placeholder; a relative one is resolved like a link, and shown from
 *   the asset protocol if the file exists (`resolveImage`).
 */

export interface MarkdownViewProps {
  text: string;
  /** Opens a relative link of the file in the preview. */
  onOpenRelative: (href: string) => void;
  /** Opens a link to the web in the browser. */
  onOpenExternal: (url: string) => void;
  /** Where a relative image can be loaded from, or `null` when it cannot be. */
  resolveImage: (src: string) => Promise<string | null>;
}

export default function MarkdownView({
  text,
  onOpenRelative,
  onOpenExternal,
  resolveImage,
}: MarkdownViewProps) {
  const components: Components = {
    a: ({ href, children }) => {
      const kind = classifyUrl(href ?? "");
      if (kind === "blocked" || href === undefined) {
        return <span className="md-link-blocked">{children}</span>;
      }
      const onClick = (event: MouseEvent) => {
        if (kind === "anchor") return;
        event.preventDefault();
        if (kind === "relative") onOpenRelative(href);
        else onOpenExternal(href);
      };
      return (
        <a
          href={href}
          className="md-link"
          title={kind === "relative" ? `Preview ${href}` : `Open ${href} in the browser`}
          onClick={onClick}
        >
          {children}
        </a>
      );
    },
    img: ({ src, alt }) => (
      <MarkdownImage
        src={typeof src === "string" ? src : ""}
        alt={alt ?? ""}
        resolveImage={resolveImage}
      />
    ),
    code: CodeBlock,
  };

  return (
    <div className="markdown-view" data-testid="markdown-view">
      <Markdown remarkPlugins={[remarkGfm]} skipHtml urlTransform={safeUrl} components={components}>
        {text}
      </Markdown>
    </div>
  );
}

function MarkdownImage({
  src,
  alt,
  resolveImage,
}: {
  src: string;
  alt: string;
  resolveImage: (src: string) => Promise<string | null>;
}) {
  const relative = classifyUrl(src) === "relative";
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (!relative) return;
    let live = true;
    void resolveImage(src).then(
      (resolved) => {
        if (live) setUrl(resolved);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [src, relative, resolveImage]);

  if (url !== null) return <img className="md-image" src={url} alt={alt} />;
  return (
    <span className="md-image-placeholder" role="img" aria-label={alt || "Image"}>
      {relative ? `Image: ${alt || src}` : `Remote image not loaded: ${alt || src}`}
    </span>
  );
}

/** Code in the text: a block, with colours when its language is known, or inline. */
function CodeBlock({ className, children }: ComponentProps<"code">) {
  const language = /language-([\w+-]+)/.exec(className ?? "")?.[1];
  const text = typeof children === "string" ? children : "";
  const [html, setHtml] = useState<string | null>(null);
  useEffect(() => {
    if (!language) return;
    let live = true;
    void highlightLines(text.replace(/\n$/, ""), language).then((lines) => {
      if (live) setHtml(lines ? lines.join("\n") : null);
    });
    return () => {
      live = false;
    };
  }, [text, language]);

  if (html !== null) {
    return <code className={className} dangerouslySetInnerHTML={{ __html: html }} />;
  }
  return <code className={className}>{children}</code>;
}
