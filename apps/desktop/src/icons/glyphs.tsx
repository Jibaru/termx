import { Glyph, type GlyphProps } from "./Glyph";

/**
 * The small glyphs of the interface, in the language of `Glyph`: line
 * drawings on the 16 point grid in one regular weight, decorative unless
 * given a label. Toolbar, footer and menus all draw from here, so they share
 * one stroke, one size and one corner radius:
 *
 * - windows and panes are a 12.7 by 10.7 frame at (1.65, 2.65) with 2.4
 *   unit corners;
 * - pages are 9.6 units wide with a folded corner;
 * - arrows and chevrons end in round caps, never in arrowheads of their own.
 */

/** The frame of the window glyphs (sidebar, splits). */
const WINDOW = <rect x="1.65" y="2.65" width="12.7" height="10.7" rx="2.4" />;
/** The outline of a page, with its folded corner, for the file glyphs. */
const PAGE =
  "M4 1.65h5l3.35 3.35v8.1a1.25 1.25 0 0 1-1.25 1.25H4a1.25 1.25 0 0 1-1.25-1.25V2.9A1.25 1.25 0 0 1 4 1.65Z";
const PAGE_FOLD = "M8.75 1.8V5.2h3.4";

export function PlusIcon(props: GlyphProps) {
  return (
    <Glyph shape="plus" {...props}>
      <path d="M8 3v10M3 8h10" />
    </Glyph>
  );
}

export function CloseIcon(props: GlyphProps) {
  return (
    <Glyph shape="close" {...props}>
      <path d="m4.25 4.25 7.5 7.5m0-7.5-7.5 7.5" />
    </Glyph>
  );
}

export function SplitRightIcon(props: GlyphProps) {
  return (
    <Glyph shape="split-right" {...props}>
      {WINDOW}
      <path d="M8 2.65v10.7" />
    </Glyph>
  );
}

export function SplitDownIcon(props: GlyphProps) {
  return (
    <Glyph shape="split-down" {...props}>
      {WINDOW}
      <path d="M1.65 8h12.7" />
    </Glyph>
  );
}

export function ResumeIcon(props: GlyphProps) {
  return (
    <Glyph shape="resume" {...props}>
      <path
        d="M5 3.6v8.8a.6.6 0 0 0 .9.5l7-4.4a.6.6 0 0 0 0-1L5.9 3.1a.6.6 0 0 0-.9.5Z"
        fill="currentColor"
      />
    </Glyph>
  );
}

export function FolderIcon(props: GlyphProps) {
  return (
    <Glyph shape="folder" {...props}>
      <path d="M1.65 4.4a1.75 1.75 0 0 1 1.75-1.75h2.7l1.6 1.7h4.9a1.75 1.75 0 0 1 1.75 1.75v5.5a1.75 1.75 0 0 1-1.75 1.75H3.4a1.75 1.75 0 0 1-1.75-1.75Z" />
    </Glyph>
  );
}

export function BranchIcon(props: GlyphProps) {
  return (
    <Glyph shape="branch" {...props}>
      <circle cx="4.6" cy="3.6" r="1.6" />
      <circle cx="4.6" cy="12.4" r="1.6" />
      <circle cx="11.4" cy="5.6" r="1.6" />
      <path d="M4.6 5.2v5.6M11.4 7.2c0 2.6-3.1 2.4-5.6 3.9" />
    </Glyph>
  );
}

/** A linked worktree: a second tree grown from the same branch. */
export function WorktreeIcon(props: GlyphProps) {
  return (
    <Glyph shape="worktree" {...props}>
      <rect x="1.65" y="1.65" width="7.7" height="7.7" rx="2" />
      <path d="M6.65 11.35v1.25a1.75 1.75 0 0 0 1.75 1.75h4.2a1.75 1.75 0 0 0 1.75-1.75V8.4a1.75 1.75 0 0 0-1.75-1.75h-1.25" />
    </Glyph>
  );
}

export function WarningIcon(props: GlyphProps) {
  return (
    <Glyph shape="warning" {...props}>
      <path d="M6.73 2.2a1.46 1.46 0 0 1 2.54 0l5.4 9.6A1.46 1.46 0 0 1 13.4 14H2.6a1.46 1.46 0 0 1-1.27-2.2Z" />
      <path d="M8 5.9v3.3" />
      <circle cx="8" cy="11.35" r=".75" fill="currentColor" stroke="none" />
    </Glyph>
  );
}

export function InfoIcon(props: GlyphProps) {
  return (
    <Glyph shape="info" {...props}>
      <circle cx="8" cy="8" r="6.35" />
      <path d="M8 7.3v3.9" />
      <circle cx="8" cy="4.95" r=".8" fill="currentColor" stroke="none" />
    </Glyph>
  );
}

export function ChevronIcon(props: GlyphProps) {
  return (
    <Glyph shape="chevron" {...props}>
      <path d="m6 3.5 4.5 4.5L6 12.5" />
    </Glyph>
  );
}

export function SidebarIcon(props: GlyphProps) {
  return (
    <Glyph shape="sidebar" {...props}>
      {WINDOW}
      <path d="M5.9 2.65v10.7" />
      <path d="M3.4 5h1.1M3.4 6.9h1.1" />
    </Glyph>
  );
}

export function MoreIcon(props: GlyphProps) {
  return (
    <Glyph shape="more" {...props}>
      <g fill="currentColor" stroke="none">
        <circle cx="3.5" cy="8" r="1.15" />
        <circle cx="8" cy="8" r="1.15" />
        <circle cx="12.5" cy="8" r="1.15" />
      </g>
    </Glyph>
  );
}

/** A file: a page with a folded corner. */
export function FileIcon(props: GlyphProps) {
  return (
    <Glyph shape="file" {...props}>
      <path d={PAGE} />
      <path d={PAGE_FOLD} />
    </Glyph>
  );
}

/** The preview pane: a page with lines of text, as the toolbar shows it. */
export function PreviewPaneIcon(props: GlyphProps) {
  return (
    <Glyph shape="preview-pane" {...props}>
      <path d={PAGE} />
      <path d={`${PAGE_FOLD}M5.4 8.4h5.2M5.4 10.9h3.6`} />
    </Glyph>
  );
}

/** What changed in a repository: a page with a plus over a minus. */
export function ChangesIcon(props: GlyphProps) {
  return (
    <Glyph shape="changes" {...props}>
      <rect x="2.75" y="1.65" width="10.5" height="12.7" rx="2.4" />
      <path d="M8 4.6v3.3M6.35 6.25h3.3M6.35 10.9h3.3" />
    </Glyph>
  );
}

/** The diff of a file: two arrows, one each way. */
export function DiffIcon(props: GlyphProps) {
  return (
    <Glyph shape="diff" {...props}>
      <path d="M2.5 5h9.5M9.5 2.5 12 5 9.5 7.5" />
      <path d="M13.5 11H4M6.5 8.5 4 11l2.5 2.5" />
    </Glyph>
  );
}

export function BackIcon(props: GlyphProps) {
  return (
    <Glyph shape="back" {...props}>
      <path d="M13 8H3.25M7.5 3.75 3.25 8l4.25 4.25" />
    </Glyph>
  );
}

export function ForwardIcon(props: GlyphProps) {
  return (
    <Glyph shape="forward" {...props}>
      <path d="M3 8h9.75M8.5 3.75 12.75 8 8.5 12.25" />
    </Glyph>
  );
}

/** Open somewhere else: an arrow out of a box. */
export function ExternalIcon(props: GlyphProps) {
  return (
    <Glyph shape="external" {...props}>
      <path d="M12.35 9v3.1a2.25 2.25 0 0 1-2.25 2.25H3.9a2.25 2.25 0 0 1-2.25-2.25V5.9A2.25 2.25 0 0 1 3.9 3.65H7" />
      <path d="M9.6 1.65h4.75V6.4M14.1 1.9 7.9 8.1" />
    </Glyph>
  );
}

export function CopyIcon(props: GlyphProps) {
  return (
    <Glyph shape="copy" {...props}>
      <rect x="5.15" y="5.15" width="9.2" height="9.2" rx="2.1" />
      <path d="M10.85 5.15V3.9a2.25 2.25 0 0 0-2.25-2.25H3.9A2.25 2.25 0 0 0 1.65 3.9v4.7a2.25 2.25 0 0 0 2.25 2.25h1.25" />
    </Glyph>
  );
}

/** Read again: a circular arrow. */
export function RefreshIcon(props: GlyphProps) {
  return (
    <Glyph shape="refresh" {...props}>
      <path d="M13.35 8a5.35 5.35 0 1 1-1.6-3.8" />
      <path d="M12.1 1.65v3h-3" />
    </Glyph>
  );
}

export function SearchIcon(props: GlyphProps) {
  return (
    <Glyph shape="search" {...props}>
      <circle cx="7" cy="7" r="4.85" />
      <path d="m10.5 10.5 3.85 3.85" />
    </Glyph>
  );
}

/** Soft wrap: a line that turns back under itself. */
export function WrapIcon(props: GlyphProps) {
  return (
    <Glyph shape="wrap" {...props}>
      <path d="M2.25 4h11.5M2.25 12h4" />
      <path d="M2.25 8h9.25a2 2 0 0 1 0 4H9.5M11 10.5 9.5 12l1.5 1.5" />
    </Glyph>
  );
}

/** An image at its own size, not fitted: arrows out to the corners. */
export function ActualSizeIcon(props: GlyphProps) {
  return (
    <Glyph shape="actual-size" {...props}>
      <path d="M1.9 6V1.9H6M10 1.9h4.1V6M14.1 10v4.1H10M6 14.1H1.9V10" />
    </Glyph>
  );
}

/** A symbolic link: a page with an arrow that bends away to where it points. */
export function SymlinkIcon(props: GlyphProps) {
  return (
    <Glyph shape="symlink" {...props}>
      <path d={PAGE} />
      <path d={`${PAGE_FOLD}M5.75 12V10a2 2 0 0 1 2-2h2.25M8.75 6.5 10.25 8l-1.5 1.5`} />
    </Glyph>
  );
}

/** Notifications: a bell. */
export function BellIcon(props: GlyphProps) {
  return (
    <Glyph shape="bell" {...props}>
      <path d="M3.9 11.1V7a4.1 4.1 0 0 1 8.2 0v4.1l1.25 1.5H2.65Z" />
      <path d="M6.4 14.35h3.2" />
    </Glyph>
  );
}

/** Notifications off: the bell, struck through. */
export function BellOffIcon(props: GlyphProps) {
  return (
    <Glyph shape="bell-off" {...props}>
      <path d="M3.9 11.1V7a4.1 4.1 0 0 1 8.2 0v4.1l1.25 1.5H2.65Z" />
      <path d="M6.4 14.35h3.2M1.9 1.9l12.2 12.2" />
    </Glyph>
  );
}

/** A new version: an arrow down into a tray. */
export function UpdateIcon(props: GlyphProps) {
  return (
    <Glyph shape="update" {...props}>
      <path d="M8 1.65v8.1M4.75 6.5 8 9.75l3.25-3.25" />
      <path d="M1.65 10.35v1.75a2.25 2.25 0 0 0 2.25 2.25h8.2a2.25 2.25 0 0 0 2.25-2.25v-1.75" />
    </Glyph>
  );
}

/** One pane: the window frame alone, for the layout control. */
export function SinglePaneIcon(props: GlyphProps) {
  return (
    <Glyph shape="single-pane" {...props}>
      {WINDOW}
    </Glyph>
  );
}

/** The activity inbox: a tray. */
export function InboxIcon(props: GlyphProps) {
  return (
    <Glyph shape="inbox" {...props}>
      <path d="M1.65 9h3.4l.9 1.7h4.1l.9-1.7h3.4" />
      <path d="M3.6 3.15h8.8l1.95 5.85v3.1a1.25 1.25 0 0 1-1.25 1.25H2.9a1.25 1.25 0 0 1-1.25-1.25V9Z" />
    </Glyph>
  );
}

/** A plus in a circle: something new, at the bottom of a list. */
export function PlusCircleIcon(props: GlyphProps) {
  return (
    <Glyph shape="plus-circle" {...props}>
      <circle cx="8" cy="8" r="6.35" />
      <path d="M8 5.2v5.6M5.2 8h5.6" />
    </Glyph>
  );
}

/** A small chevron pointing down: what a pull-down button opens. */
export function ChevronDownIcon(props: GlyphProps) {
  return (
    <Glyph shape="chevron-down" {...props}>
      <path d="m3.5 6 4.5 4.5L12.5 6" />
    </Glyph>
  );
}

// --- The sections of the settings -----------------------------------------

/** The settings: a gear. */
export function GearIcon(props: GlyphProps) {
  return (
    <Glyph shape="gear" {...props}>
      <circle cx="8" cy="8" r="2.1" />
      <path d="M8 1.65v1.9M8 12.45v1.9M1.65 8h1.9M12.45 8h1.9M3.5 3.5l1.35 1.35M11.15 11.15l1.35 1.35M3.5 12.5l1.35-1.35M11.15 4.85l1.35-1.35" />
      <circle cx="8" cy="8" r="4.6" />
    </Glyph>
  );
}

/** Key bindings: a keyboard. */
export function KeyboardIcon(props: GlyphProps) {
  return (
    <Glyph shape="keyboard" {...props}>
      <rect x="1.65" y="3.65" width="12.7" height="8.7" rx="2.4" />
      <path d="M4.4 6.5h.01M6.8 6.5h.01M9.2 6.5h.01M11.6 6.5h.01M5.4 9.6h5.2" />
    </Glyph>
  );
}

/** A terminal or a shell: a window with a prompt. */
export function TerminalIcon(props: GlyphProps) {
  return (
    <Glyph shape="terminal" {...props}>
      {WINDOW}
      <path d="m4.6 6.3 1.9 1.7-1.9 1.7M8.2 10.1h3" />
    </Glyph>
  );
}

/** Type: a capital A. */
export function TextIcon(props: GlyphProps) {
  return (
    <Glyph shape="text" {...props}>
      <path d="M3.2 13.35 8 2.65l4.8 10.7M5 9.5h6" />
    </Glyph>
  );
}

/** Appearance: a circle half filled. */
export function AppearanceIcon(props: GlyphProps) {
  return (
    <Glyph shape="appearance" {...props}>
      <circle cx="8" cy="8" r="6.35" />
      <path d="M8 1.65a6.35 6.35 0 0 1 0 12.7Z" fill="currentColor" />
    </Glyph>
  );
}

/** Claude Code: a four-pointed spark. */
export function SparkIcon(props: GlyphProps) {
  return (
    <Glyph shape="spark" {...props}>
      <path d="M8 1.65c.5 3.35 1.65 4.85 5.35 6.35C9.65 9.5 8.5 11 8 14.35 7.5 11 6.35 9.5 2.65 8 6.35 6.5 7.5 5 8 1.65Z" />
    </Glyph>
  );
}

/** The editor: a pencil. */
export function PencilIcon(props: GlyphProps) {
  return (
    <Glyph shape="pencil" {...props}>
      <path d="M10.6 2.6a1.6 1.6 0 0 1 2.3 0l.5.5a1.6 1.6 0 0 1 0 2.3L5.6 13.2l-3.3.5.5-3.3Z" />
      <path d="m9.4 3.8 2.8 2.8" />
    </Glyph>
  );
}

/** Tools for Claude: a plug. */
export function PlugIcon(props: GlyphProps) {
  return (
    <Glyph shape="plug" {...props}>
      <path d="M5.6 1.65v3M10.4 1.65v3M3.9 4.65h8.2v2.2a4.1 4.1 0 0 1-8.2 0Z" />
      <path d="M8 10.95v3.4" />
    </Glyph>
  );
}

/** The log: lines of a list. */
export function ListIcon(props: GlyphProps) {
  return (
    <Glyph shape="list" {...props}>
      <path d="M5.4 4h8.95M5.4 8h8.95M5.4 12h8.95M1.9 4h.01M1.9 8h.01M1.9 12h.01" />
    </Glyph>
  );
}

/** Sessions: windows stacked. */
export function StackIcon(props: GlyphProps) {
  return (
    <Glyph shape="stack" {...props}>
      <rect x="1.65" y="5.15" width="10.2" height="9.2" rx="2.4" />
      <path d="M4.4 2.9a1.25 1.25 0 0 1 1.25-1.25h6.45a2.25 2.25 0 0 1 2.25 2.25v6.45a1.25 1.25 0 0 1-1.25 1.25" />
    </Glyph>
  );
}

/** The chevrons of a pop-up button: one up, one down. */
export function ChevronUpDownIcon(props: GlyphProps) {
  return (
    <Glyph shape="chevron-up-down" {...props}>
      <path d="m4.75 6 3.25-3.25L11.25 6M4.75 10 8 13.25 11.25 10" />
    </Glyph>
  );
}
