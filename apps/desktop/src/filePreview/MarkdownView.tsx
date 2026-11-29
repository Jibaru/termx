import { type ComponentProps, type MouseEvent, useEffect, useState } from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";

import { highlightLines } from "./highlight";
import type { MarkdownImage as MarkdownImageInfo } from "./previewStore";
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
 *   the termx-preview protocol if the file exists (`resolveImage`).
 */

export interface MarkdownViewProps {
  text: string;
  /** Opens a relative link of the file in the preview. */
  onOpenRelative: (href: string) => void;
  /** Opens a link to the web in the browser. */
  onOpenExternal: (url: string) => void;
  /** Where a relative image can be loaded from, or `null` when it cannot be. */
  resolveImage: ResolveImage;
}

/**
 * Where a relative image is loaded from. Without `allowOutside`, an image
 * outside the folders of the session is `outside`, to show on a click.
 */
export type ResolveImage = (src: string, allowOutside?: boolean) => Promise<MarkdownImageInfo>;

export default function MarkdownView({
  text,
  onOpenRelative,
  onOpenExternal,
  resolveImage,
}: MarkdownViewProps) {
  const components: Components = {
    // `id`, `aria-*` and `data-*` of footnotes are kept: the links point at them.
    a: ({ href, children, className, ...props }) => {
      const attributes = linkAttributes(props);
      const kind = classifyUrl(href ?? "");
      if (kind === "blocked" || href === undefined) {
        return <span className="md-link-blocked">{children}</span>;
      }
      const onClick = (event: MouseEvent<HTMLAnchorElement>) => {
        // Never the page's own navigation: an anchor would change the
        // location of the window, a link would leave it.
        event.preventDefault();
        if (kind === "anchor") {
          const root = event.currentTarget.closest(".markdown-view");
          if (root) anchorTarget(root, href.slice(1))?.scrollIntoView({ block: "start" });
        } else if (kind === "relative") onOpenRelative(href);
        else onOpenExternal(href);
      };
      const title =
        kind === "anchor"
          ? undefined
          : kind === "relative"
            ? `Preview ${href}`
            : `Open ${href} in the browser`;
      return (
        <a
          {...attributes}
          href={href}
          className={className ? `md-link ${className}` : "md-link"}
          title={title}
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

/** The `id`, `aria-*` and `data-*` attributes of a link, and nothing else. */
function linkAttributes(props: Record<string, unknown>): Record<string, string> {
  const kept: Record<string, string> = {};
  for (const [name, value] of Object.entries(props)) {
    if (name !== "id" && !/^(aria|data)-/.test(name)) continue;
    if (typeof value === "string") kept[name] = value;
    else if (typeof value === "number" || typeof value === "boolean") kept[name] = String(value);
  }
  return kept;
}

/**
 * What an anchor of the file points at, inside the file: an element with
 * that id (footnotes carry the `user-content-` prefix react-markdown gives
 * them), else a heading whose text makes that slug, as GitHub writes it.
 */
function anchorTarget(root: Element, fragment: string): Element | null {
  let id = fragment;
  try {
    id = decodeURIComponent(fragment);
  } catch {
    // As written.
  }
  if (id === "") return null;
  for (const element of root.querySelectorAll("[id]")) {
    if (element.id === id || element.id === `user-content-${id}`) return element;
  }
  for (const heading of root.querySelectorAll("h1, h2, h3, h4, h5, h6")) {
    if (slug(heading.textContent) === id.toLowerCase()) return heading;
  }
  return null;
}

function slug(text: string): string {
  return text
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, "")
    .replace(/\s/g, "-");
}

function MarkdownImage({
  src,
  alt,
  resolveImage,
}: {
  src: string;
  alt: string;
  resolveImage: ResolveImage;
}) {
  const relative = classifyUrl(src) === "relative";
  const [image, setImage] = useState<MarkdownImageInfo>({ kind: "none" });
  useEffect(() => {
    if (!relative) return;
    let live = true;
    void resolveImage(src).then(
      (resolved) => {
        if (live) setImage(resolved);
      },
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [src, relative, resolveImage]);

  if (image.kind === "url") return <img className="md-image" src={image.url} alt={alt} />;
  if (image.kind === "outside") {
    // Never loaded on its own: the page would read a file out of the
    // project as soon as it is shown.
    return (
      <span className="md-image-placeholder md-image-outside" data-testid="md-image-outside">
        Image outside the project, at {image.path}.{" "}
        <button
          type="button"
          className="link-button"
          onClick={() => {
            void resolveImage(src, true).then(setImage, () => undefined);
          }}
        >
          Show it
        </button>
      </span>
    );
  }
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
