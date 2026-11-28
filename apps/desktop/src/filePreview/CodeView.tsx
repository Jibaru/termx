import { type KeyboardEvent, type ReactNode, useEffect, useMemo, useRef, useState } from "react";

import { CloseIcon } from "../icons/glyphs";
import {
  changedRange,
  findMatches,
  FLASH_MS,
  type Match,
  MAX_MATCHES,
  splitLines,
} from "./codeText";
import { highlightLines } from "./highlight";

interface CodeViewProps {
  text: string;
  /** The language, as the Rust side names it; plain text without one. */
  language?: string;
  /** The line a link pointed at, from 1: highlighted and scrolled to. */
  line?: number;
  /** Counts reloads after a change on disk (see `PreviewState.revision`). */
  revision: number;
  wrap: boolean;
  /** Counts the requests to search (Cmd+F, Ctrl+F): each one opens the search. */
  findRequest: number;
  /** What the region is called, for screen readers. */
  label: string;
}

/**
 * A file as text: line numbers, colours once its language is loaded, the
 * line a link pointed at, and a search. Read only.
 */
export function CodeView({
  text,
  language,
  line,
  revision,
  wrap,
  findRequest,
  label,
}: CodeViewProps) {
  const lines = useMemo(() => splitLines(text), [text]);
  const [html, setHtml] = useState<{ text: string; lines: string[] } | null>(null);
  const [find, setFind] = useState({ query: "", active: 0, closedAt: 0 });
  // Open while a request came after the last close.
  const findOpen = findRequest > find.closedAt;
  const region = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  // What changed on disk is marked for a moment: worked out while
  // rendering the new text, from the text seen before.
  const [seen, setSeen] = useState({ lines, revision });
  const [flash, setFlash] = useState<{ from: number; to: number } | null>(null);
  if (seen.lines !== lines || seen.revision !== revision) {
    const changed = revision !== seen.revision ? changedRange(seen.lines, lines) : null;
    setSeen({ lines, revision });
    if (changed) setFlash(changed);
  }
  useEffect(() => {
    if (!flash) return;
    const timer = setTimeout(() => {
      setFlash(null);
    }, FLASH_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [flash]);

  // Colours arrive once highlight.js and the language are loaded.
  useEffect(() => {
    let live = true;
    void highlightLines(text, language).then((result) => {
      if (live) setHtml(result ? { text, lines: result } : null);
    });
    return () => {
      live = false;
    };
  }, [text, language]);
  const highlighted = html?.text === text ? html.lines : null;

  // The line pointed at, in the middle of the view. Not again after a
  // reload: the user may have scrolled away.
  useEffect(() => {
    if (line === undefined) return;
    region.current
      ?.querySelector(`[data-line="${String(line)}"]`)
      ?.scrollIntoView({ block: "center" });
  }, [line]);

  useEffect(() => {
    if (findRequest === 0) return;
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.select();
    });
  }, [findRequest]);

  const matches = useMemo(
    () => findMatches(lines, findOpen ? find.query : ""),
    [lines, findOpen, find.query],
  );
  const active = matches.length === 0 ? -1 : Math.min(find.active, matches.length - 1);
  const byLine = useMemo(() => {
    const map = new Map<number, Match[]>();
    for (const match of matches) {
      const list = map.get(match.line);
      if (list) list.push(match);
      else map.set(match.line, [match]);
    }
    return map;
  }, [matches]);

  useEffect(() => {
    const match = matches[active];
    if (!match) return;
    region.current
      ?.querySelector(`[data-line="${String(match.line)}"]`)
      ?.scrollIntoView({ block: "nearest" });
  }, [matches, active]);

  const step = (delta: 1 | -1) => {
    if (matches.length === 0) return;
    setFind((current) => ({
      ...current,
      active: (Math.max(0, active) + delta + matches.length) % matches.length,
    }));
  };

  const onFindKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      step(event.shiftKey ? -1 : 1);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      closeFind();
    }
  };

  const closeFind = () => {
    setFind({ query: "", active: 0, closedAt: findRequest });
    region.current?.focus();
  };

  const activeMatch = matches[active];
  return (
    <div className="code-view">
      {findOpen && (
        <div className="find-bar" role="search" aria-label="Search in the file">
          <input
            ref={input}
            className="text-input find-input"
            type="search"
            aria-label="Find in the file"
            placeholder="Find"
            value={find.query}
            data-testid="find-input"
            onChange={(event) => {
              setFind({ ...find, query: event.target.value, active: 0 });
            }}
            onKeyDown={onFindKey}
          />
          <span className="find-count" aria-live="polite" data-testid="find-count">
            {find.query === ""
              ? ""
              : matches.length === 0
                ? "No results"
                : `${String(active + 1)} of ${String(matches.length)}${matches.length >= MAX_MATCHES ? "+" : ""}`}
          </span>
          <button
            type="button"
            className="icon-button"
            aria-label="Close the search"
            onClick={closeFind}
          >
            <CloseIcon size={12} />
          </button>
        </div>
      )}
      <div
        ref={region}
        className="code-lines"
        data-wrap={wrap || undefined}
        role="region"
        aria-label={label}
        tabIndex={0}
        data-testid="code-view"
      >
        {lines.map((content, index) => {
          const number = index + 1;
          const lineMatches = byLine.get(number);
          return (
            <div
              key={number}
              className="code-line"
              data-line={number}
              data-target={number === line || undefined}
              data-flash={flash && number >= flash.from && number <= flash.to ? true : undefined}
            >
              <span className="code-gutter" aria-hidden="true">
                {number}
              </span>
              {lineMatches ? (
                <code className="code-text">{marked(content, lineMatches, activeMatch)}</code>
              ) : highlighted?.[index] !== undefined ? (
                <code
                  className="code-text"
                  dangerouslySetInnerHTML={{ __html: highlighted[index] }}
                />
              ) : (
                <code className="code-text">{content}</code>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}

function marked(
  content: string,
  matches: readonly Match[],
  active: Match | undefined,
): ReactNode[] {
  const parts: ReactNode[] = [];
  let at = 0;
  for (const match of matches) {
    if (match.start > at) parts.push(content.slice(at, match.start));
    parts.push(
      <mark key={match.start} className="find-match" data-active={match === active || undefined}>
        {content.slice(match.start, match.end)}
      </mark>,
    );
    at = match.end;
  }
  if (at < content.length) parts.push(content.slice(at));
  return parts;
}
