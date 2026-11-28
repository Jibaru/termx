import {
  type KeyboardEvent,
  type ReactNode,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { CloseIcon } from "../icons/glyphs";
import {
  centredTop,
  changedRange,
  FALLBACK_VIEWPORT,
  findMatches,
  FLASH_MS,
  lineOffsets,
  type Match,
  MAX_MATCHES,
  splitLines,
  visibleRange,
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

/** Used before the pane is measured: the width of a character, and of the pane. */
const FALLBACK_CHAR_WIDTH = 7.2;
const FALLBACK_WIDTH = 640;
/** The gutter (5ch and 1ch of padding) and the padding on the right, in characters. */
const GUTTER_CHARS = 6;
const RIGHT_PADDING_PX = 12;

/**
 * A file as text: line numbers, colours once its language is loaded, the
 * line a link pointed at, and a search. Read only.
 *
 * Only the rows in view, and `OVERSCAN` around them, are rendered (see
 * `lineOffsets` in `codeText.ts`): a file of 2 MiB costs a screenful, and
 * a key typed in the search renders that screenful again, not the file.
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
  // Lower case once per text, not on every key typed in the search.
  const lowered = useMemo(() => lines.map((each) => each.toLowerCase()), [lines]);
  const [size, setSize] = useState({ width: 0, height: 0, charWidth: 0 });
  const viewport = size.height || FALLBACK_VIEWPORT;
  const columns = wrap
    ? Math.max(
        8,
        Math.floor(
          ((size.width || FALLBACK_WIDTH) - RIGHT_PADDING_PX) /
            (size.charWidth || FALLBACK_CHAR_WIDTH) -
            GUTTER_CHARS,
        ),
      )
    : null;
  const offsets = useMemo(() => lineOffsets(lines, columns), [lines, columns]);
  /** Where the view is scrolled; `request` counts the scrolls termx asks for. */
  const [scroll, setScroll] = useState(() => ({
    top: line === undefined ? 0 : centredTop(offsets, line - 1, viewport),
    request: line === undefined ? 0 : 1,
  }));
  const [seenLine, setSeenLine] = useState(line);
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

  // The line pointed at, in the middle of the view; again when another
  // line of the same file is opened, not after a reload.
  if (line !== seenLine) {
    setSeenLine(line);
    if (line !== undefined) {
      setScroll((current) => ({
        top: centredTop(offsets, line - 1, viewport),
        request: current.request + 1,
      }));
    }
  }

  // Scrolls termx asked for reach the element; those of the user come back
  // through `onScroll`.
  useLayoutEffect(() => {
    if (scroll.request === 0 || !region.current) return;
    region.current.scrollTop = scroll.top;
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a new request scrolls.
  }, [scroll.request]);

  // The size of the pane and of a character, for the rows in view and for
  // wrapping. Measured by the browser; tests, without layout, keep the
  // fallbacks.
  useEffect(() => {
    const element = region.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const measure = () => {
      const ruler = element.querySelector<HTMLElement>(".code-ruler");
      setSize({
        width: element.clientWidth,
        height: element.clientHeight,
        charWidth: ruler ? ruler.getBoundingClientRect().width / 10 : 0,
      });
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, []);

  useEffect(() => {
    if (findRequest === 0) return;
    requestAnimationFrame(() => {
      input.current?.focus();
      input.current?.select();
    });
  }, [findRequest]);

  const matches = useMemo(
    () => findMatches(lines, findOpen ? find.query : "", lowered),
    [lines, lowered, findOpen, find.query],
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

  // The match the search is on is brought into view, once per match: as
  // the query is typed and as Enter moves through the matches.
  const activeMatch = matches[active];
  const activeKey = activeMatch ? `${find.query}\u0000${String(active)}` : null;
  const [seenMatch, setSeenMatch] = useState<string | null>(null);
  if (activeKey !== seenMatch) {
    setSeenMatch(activeKey);
    if (activeMatch) {
      const index = activeMatch.line - 1;
      const start = offsets[index] ?? 0;
      const end = offsets[index + 1] ?? start;
      if (start < scroll.top || end > scroll.top + viewport) {
        setScroll((current) => ({
          top: centredTop(offsets, index, viewport),
          request: current.request + 1,
        }));
      }
    }
  }

  const step = (delta: 1 | -1) => {
    if (matches.length === 0) return;
    // From the state, not this render: two keys may come before the next one.
    setFind((current) => {
      const at = Math.max(0, Math.min(current.active, matches.length - 1));
      return { ...current, active: (at + delta + matches.length) % matches.length };
    });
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

  const { first, last } = visibleRange(offsets, scroll.top, viewport);
  const rows: ReactNode[] = [];
  for (let index = first; index <= last; index++) {
    const number = index + 1;
    const content = lines[index] ?? "";
    const lineMatches = byLine.get(number);
    const html = highlighted?.[index];
    rows.push(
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
        ) : html !== undefined ? (
          <code className="code-text" dangerouslySetInnerHTML={{ __html: html }} />
        ) : (
          <code className="code-text">{content}</code>
        )}
      </div>,
    );
  }
  const above = offsets[first] ?? 0;
  const below = (offsets[lines.length] ?? 0) - (offsets[last + 1] ?? 0);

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
        data-rows={rows.length}
        onScroll={(event) => {
          const top = event.currentTarget.scrollTop;
          setScroll((current) => (current.top === top ? current : { ...current, top }));
        }}
      >
        <span className="code-ruler" aria-hidden="true">
          0000000000
        </span>
        <div style={{ height: above }} aria-hidden="true" />
        {rows}
        <div style={{ height: below }} aria-hidden="true" />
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
