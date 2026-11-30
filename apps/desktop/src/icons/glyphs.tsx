import { Glyph, type GlyphProps } from "./Glyph";

/**
 * The small glyphs of the interface, in the language of `Glyph`: line
 * drawings on the 16-unit grid, decorative unless given a label.
 */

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
      <path d="m4 4 8 8m0-8-8 8" />
    </Glyph>
  );
}

export function SplitRightIcon(props: GlyphProps) {
  return (
    <Glyph shape="split-right" {...props}>
      <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2" />
      <path d="M8 2.75v10.5" />
      <path d="M10.25 8h1.75" />
    </Glyph>
  );
}

export function SplitDownIcon(props: GlyphProps) {
  return (
    <Glyph shape="split-down" {...props}>
      <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2" />
      <path d="M1.75 8h12.5" />
      <path d="M8 10v1.5" />
    </Glyph>
  );
}

export function ResumeIcon(props: GlyphProps) {
  return (
    <Glyph shape="resume" {...props}>
      <path d="M4.75 3.25v9.5L12.5 8Z" fill="currentColor" />
    </Glyph>
  );
}

export function FolderIcon(props: GlyphProps) {
  return (
    <Glyph shape="folder" {...props}>
      <path d="M1.75 4.25a1.5 1.5 0 0 1 1.5-1.5h3l1.5 1.75h5a1.5 1.5 0 0 1 1.5 1.5v5.75a1.5 1.5 0 0 1-1.5 1.5h-9.5a1.5 1.5 0 0 1-1.5-1.5Z" />
    </Glyph>
  );
}

export function BranchIcon(props: GlyphProps) {
  return (
    <Glyph shape="branch" {...props}>
      <circle cx="4.5" cy="3.5" r="1.5" />
      <circle cx="4.5" cy="12.5" r="1.5" />
      <circle cx="11.5" cy="5" r="1.5" />
      <path d="M4.5 5v6M11.5 6.5c0 2.75-7 2-7 4.5" />
    </Glyph>
  );
}

/** A linked worktree: a second tree grown from the same branch. */
export function WorktreeIcon(props: GlyphProps) {
  return (
    <Glyph shape="worktree" {...props}>
      <rect x="1.75" y="1.75" width="7.5" height="7.5" rx="1.5" />
      <path d="M6.75 11.25v1.5a1.5 1.5 0 0 0 1.5 1.5h4.5a1.5 1.5 0 0 0 1.5-1.5v-4.5a1.5 1.5 0 0 0-1.5-1.5h-1.5" />
    </Glyph>
  );
}

export function WarningIcon(props: GlyphProps) {
  return (
    <Glyph shape="warning" {...props}>
      <path d="M8 1.75 14.5 13.5h-13Z" />
      <path d="M8 6v3.5" />
      <path d="M8 11.75h.01" strokeWidth="2" />
    </Glyph>
  );
}

export function InfoIcon(props: GlyphProps) {
  return (
    <Glyph shape="info" {...props}>
      <circle cx="8" cy="8" r="6" />
      <path d="M8 7.25v4" />
      <path d="M8 4.75h.01" strokeWidth="2" />
    </Glyph>
  );
}

export function ChevronIcon(props: GlyphProps) {
  return (
    <Glyph shape="chevron" {...props}>
      <path d="m6 3.75 4.25 4.25L6 12.25" />
    </Glyph>
  );
}

export function SidebarIcon(props: GlyphProps) {
  return (
    <Glyph shape="sidebar" {...props}>
      <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2" />
      <path d="M6 2.75v10.5" />
    </Glyph>
  );
}

export function MoreIcon(props: GlyphProps) {
  return (
    <Glyph shape="more" {...props}>
      <path d="M3.5 8h.01M8 8h.01M12.5 8h.01" strokeWidth="2.25" />
    </Glyph>
  );
}

/** A file: a page with a folded corner. */
export function FileIcon(props: GlyphProps) {
  return (
    <Glyph shape="file" {...props}>
      <path d="M3.75 1.75h5.5l3 3v9.5h-8.5Z" />
      <path d="M9.25 1.75v3h3" />
    </Glyph>
  );
}

/** The preview pane: a window with a panel on its right. */
export function PreviewPaneIcon(props: GlyphProps) {
  return (
    <Glyph shape="preview-pane" {...props}>
      <rect x="1.75" y="2.75" width="12.5" height="10.5" rx="2" />
      <path d="M10 2.75v10.5" />
      <path d="M11.75 5.5h.75M11.75 8h.75" />
    </Glyph>
  );
}

/** What changed in a repository: a page with a plus over a minus. */
export function ChangesIcon(props: GlyphProps) {
  return (
    <Glyph shape="changes" {...props}>
      <path d="M3.75 1.75h8.5v12.5h-8.5Z" />
      <path d="M8 4.5v3.5M6.25 6.25h3.5M6.25 10.75h3.5" />
    </Glyph>
  );
}

/** The diff of a file: two arrows, one each way. */
export function DiffIcon(props: GlyphProps) {
  return (
    <Glyph shape="diff" {...props}>
      <path d="M2.5 5h9M9 2.5 11.5 5 9 7.5" />
      <path d="M13.5 11h-9M7 8.5 4.5 11 7 13.5" />
    </Glyph>
  );
}

export function BackIcon(props: GlyphProps) {
  return (
    <Glyph shape="back" {...props}>
      <path d="M13 8H3.5M7.5 4 3.5 8l4 4" />
    </Glyph>
  );
}

export function ForwardIcon(props: GlyphProps) {
  return (
    <Glyph shape="forward" {...props}>
      <path d="M3 8h9.5M8.5 4l4 4-4 4" />
    </Glyph>
  );
}

/** Open somewhere else: an arrow out of a box. */
export function ExternalIcon(props: GlyphProps) {
  return (
    <Glyph shape="external" {...props}>
      <path d="M12.25 9v3.25a1.5 1.5 0 0 1-1.5 1.5h-7a1.5 1.5 0 0 1-1.5-1.5v-7a1.5 1.5 0 0 1 1.5-1.5H7" />
      <path d="M9.5 2.25h4.25V6.5M13.5 2.5 7.75 8.25" />
    </Glyph>
  );
}

export function CopyIcon(props: GlyphProps) {
  return (
    <Glyph shape="copy" {...props}>
      <rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5" />
      <path d="M10.75 5.25v-1.5a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5" />
    </Glyph>
  );
}

/** Read again: a circular arrow. */
export function RefreshIcon(props: GlyphProps) {
  return (
    <Glyph shape="refresh" {...props}>
      <path d="M13 8a5 5 0 1 1-1.5-3.55" />
      <path d="M12 1.75v3h-3" />
    </Glyph>
  );
}

export function SearchIcon(props: GlyphProps) {
  return (
    <Glyph shape="search" {...props}>
      <circle cx="7" cy="7" r="4.5" />
      <path d="m10.5 10.5 3.25 3.25" />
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
      <path d="M2.25 6V2.25H6M10 2.25h3.75V6M13.75 10v3.75H10M6 13.75H2.25V10" />
    </Glyph>
  );
}

/** A symbolic link: a page with an arrow that bends away to where it points. */
export function SymlinkIcon(props: GlyphProps) {
  return (
    <Glyph shape="symlink" {...props}>
      <path d="M3.75 1.75h5.5l3 3v9.5h-8.5Z" />
      <path d="M6 12V9.5a2 2 0 0 1 2-2h2.5M9 6l1.5 1.5L9 9" />
    </Glyph>
  );
}

/** Notifications: a bell. */
export function BellIcon(props: GlyphProps) {
  return (
    <Glyph shape="bell" {...props}>
      <path d="M4 11.25V7a4 4 0 0 1 8 0v4.25l1.25 1.5H2.75Z" />
      <path d="M6.5 14.25h3" />
    </Glyph>
  );
}

/** Notifications off: the bell, struck through. */
export function BellOffIcon(props: GlyphProps) {
  return (
    <Glyph shape="bell-off" {...props}>
      <path d="M4 11.25V7a4 4 0 0 1 8 0v4.25l1.25 1.5H2.75Z" />
      <path d="M6.5 14.25h3M2 2l12 12" />
    </Glyph>
  );
}

/** A new version: an arrow down into a tray. */
export function UpdateIcon(props: GlyphProps) {
  return (
    <Glyph shape="update" {...props}>
      <path d="M8 2v8M4.75 6.75 8 10l3.25-3.25" />
      <path d="M2.25 10.5v1.75a1.5 1.5 0 0 0 1.5 1.5h8.5a1.5 1.5 0 0 0 1.5-1.5V10.5" />
    </Glyph>
  );
}
