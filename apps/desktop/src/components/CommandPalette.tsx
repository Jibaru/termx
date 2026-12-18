import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";

import { isComposing, isModifierOnly } from "../config/capture";
import {
  chordMatches,
  COMMAND_LABELS,
  type CommandId,
  MENU_ENTRIES,
  menuShortcuts,
} from "../keybindings/keybindings";
import { reportError } from "../lib/errorReporting";
import type { ConfigChangeOp } from "../lib/ipc";
import { KindIcon } from "../icons/KindIcon";
import {
  BackIcon,
  ChangesIcon,
  CloseIcon,
  FileIcon,
  ForwardIcon,
  InboxIcon,
  PlusIcon,
  PreviewPaneIcon,
  RefreshIcon,
  SearchIcon,
  SidebarIcon,
  SplitDownIcon,
  SplitRightIcon,
  WarningIcon,
} from "../icons/glyphs";
import type { GlyphProps } from "../icons/Glyph";
import { buildSidebar } from "../workspace/grouping";
import { sessionKeyEquivalents } from "../workspace/keyEquivalents";
import {
  groupResults,
  type PaletteItem,
  paletteItems,
  type RankedItem,
  searchPalette,
} from "../palette/search";
import { planRebind, type RebindPlan } from "../palette/rebind";
import { describeCommandError } from "../workspace/describe";
import {
  useConfigView,
  useShownWorkspace,
  useWorkbenchContext,
  useWorkspace,
} from "../workspace/context";
import { ActionBar } from "./ActionBar";
import { panelKeys } from "./panelKeys";
import { Modal } from "./Modal";

/** What the palette is doing. */
type Mode =
  | { kind: "browse" }
  /** Waiting for the new chord of `command`. */
  | { kind: "recording"; command: CommandId }
  /** The chord pressed is another command's: swap, or cancel. */
  | { kind: "conflict"; command: CommandId; plan: Extract<RebindPlan, { kind: "conflict" }> };

/** The glyph at the start of the row of a command, for those that have one. */
const COMMAND_GLYPHS: Partial<Record<CommandId, (props: GlyphProps) => React.JSX.Element>> = {
  newSession: PlusIcon,
  newSiblingSession: PlusIcon,
  closeSession: CloseIcon,
  closePane: CloseIcon,
  reopenClosedSession: RefreshIcon,
  splitRight: SplitRightIcon,
  splitDown: SplitDownIcon,
  toggleSidebar: SidebarIcon,
  focusSidebar: SidebarIcon,
  focusBack: BackIcon,
  focusForward: ForwardIcon,
  jumpToWaitingSession: WarningIcon,
  nextWaitingSession: WarningIcon,
  openActivity: InboxIcon,
  toggleSidebarSort: SidebarIcon,
  togglePreview: PreviewPaneIcon,
  openChanges: ChangesIcon,
  previewLastPath: FileIcon,
  findInPreview: SearchIcon,
};

/** The id of the element of an item, for `aria-activedescendant`. */
function optionId(item: PaletteItem): string {
  return `palette-option-${item.key.replace(/[^A-Za-z0-9_-]/g, "-")}`;
}

interface CommandPaletteProps {
  /** Runs a command as its shortcut would. */
  run: (command: CommandId) => void;
}

/**
 * The command palette: every command that can be bound to a key, with its
 * shortcut, and every session, found by typing a few letters of their
 * names. Up and Down move, Enter runs the command or shows the session,
 * Escape closes and gives the keyboard back where it was.
 *
 * Cmd+Enter (Ctrl+Enter elsewhere), or **Change shortcut**, records a new
 * shortcut for the command selected: the next chord pressed. One that
 * another command has is not taken without asking: **Swap** gives that
 * command the old shortcut of this one, **Cancel** changes nothing. The
 * change is written to `config.toml` the way the settings write it, and
 * applies at once.
 */
export function CommandPalette({ run }: CommandPaletteProps) {
  const { workbench, bindings, platform } = useWorkbenchContext();
  const workspace = useShownWorkspace(useWorkspace());
  const view = useConfigView();
  const [query, setQuery] = useState("");
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>({ kind: "browse" });
  const [message, setMessage] = useState<{ text: string; error: boolean } | null>(null);
  const input = useRef<HTMLInputElement>(null);
  const swapButton = useRef<HTMLButtonElement>(null);

  const sessions = useMemo(() => {
    if (!workspace) return [];
    const order = buildSidebar(workspace).order;
    return order.flatMap((id) => workspace.sessions.filter((session) => session.id === id));
  }, [workspace]);
  const keyEquivalents = useMemo(
    () => (workspace ? sessionKeyEquivalents(workspace, bindings, platform) : new Map()),
    [workspace, bindings, platform],
  );
  const items = useMemo(
    () => paletteItems(bindings, platform, sessions, keyEquivalents),
    [bindings, platform, sessions, keyEquivalents],
  );
  // In groups, commands and sessions: the selection moves in the order shown.
  const groups = useMemo(() => groupResults(searchPalette(items, query)), [items, query]);
  const results = useMemo(() => groups.flatMap((group) => group.results), [groups]);
  const selectedIndex = Math.max(
    0,
    results.findIndex((result) => result.item.key === selectedKey),
  );
  const selected: RankedItem | undefined = results[selectedIndex];

  useEffect(() => {
    if (selected) {
      document.getElementById(optionId(selected.item))?.scrollIntoView({ block: "nearest" });
    }
  }, [selected]);

  // The keyboard comes back to the field once a shortcut is changed.
  useEffect(() => {
    // Recording keeps the keyboard in the field too: the chord is read
    // before it reaches it.
    if (mode.kind === "browse" || mode.kind === "recording") input.current?.focus();
    if (mode.kind === "conflict") swapButton.current?.focus();
  }, [mode.kind]);

  const recording = mode.kind === "recording" ? mode.command : null;

  // While a chord is pressed, the menu bar of macOS must not take it.
  useEffect(() => {
    if (recording === null || platform !== "macos") return;
    const backend = workbench.workspace.backend;
    const none = MENU_ENTRIES.map(({ command }) => ({ command, accelerator: null }));
    backend.setMenuShortcuts(none).catch((error: unknown) => {
      reportError("palette-menu", error);
    });
    return () => {
      backend.setMenuShortcuts(menuShortcuts(bindings)).catch((error: unknown) => {
        reportError("palette-menu", error);
      });
    };
  }, [recording, platform, bindings, workbench]);

  const apply = async (
    command: CommandId,
    changes: ConfigChangeOp[],
    fallback: ConfigChangeOp[],
  ) => {
    const label = COMMAND_LABELS[command];
    try {
      let result = await workbench.config.set(changes);
      if (!result.applied && fallback.length > 0) {
        const here = await workbench.config.set(fallback);
        if (here.applied) result = here;
      }
      if (result.applied) {
        setMessage({ text: `Shortcut of “${label}” changed.`, error: false });
        workbench.announce(`Shortcut of ${label} changed.`);
      } else {
        setMessage({
          text: result.problems.map((problem) => problem.message).join(" "),
          error: true,
        });
      }
    } catch (error) {
      setMessage({ text: describeCommandError(error), error: true });
    }
  };

  // Recording: the next chord, before anything else sees it.
  useEffect(() => {
    if (recording === null) return;
    const command = recording;
    const onKeyDown = (event: globalThis.KeyboardEvent) => {
      // An input method composing a character is not a chord.
      if (isComposing(event)) return;
      event.preventDefault();
      event.stopPropagation();
      if (isModifierOnly(event)) return;
      const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
      if (event.code === "Escape" && plain) {
        setMessage(null);
        setMode({ kind: "browse" });
        return;
      }
      const plan = planRebind(
        command,
        event,
        bindings,
        platform,
        view?.effective.config.keybindings ?? {},
      );
      switch (plan.kind) {
        case "unknownKey":
          setMessage({ text: "termx does not know this key: press another one.", error: true });
          return;
        case "unchanged":
          setMessage({ text: `${plan.shown} is already its shortcut.`, error: false });
          setMode({ kind: "browse" });
          return;
        case "set":
          setMode({ kind: "browse" });
          void apply(command, plan.changes, plan.fallback);
          return;
        case "conflict":
          setMessage(null);
          setMode({ kind: "conflict", command, plan });
          return;
      }
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
    // `apply` changes every render; what it reads is in the dependencies.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [recording, bindings, platform, view]);

  const startRecording = (item: PaletteItem | undefined) => {
    if (item?.kind !== "command") return;
    if (!view?.available) {
      setMessage({
        text: "termx has no configuration folder: shortcuts cannot be changed.",
        error: true,
      });
      return;
    }
    setMessage(null);
    setMode({ kind: "recording", command: item.command });
  };

  const choose = (item: PaletteItem | undefined) => {
    if (!item) return;
    workbench.closeDialog();
    if (item.kind === "command") run(item.command);
    else void workbench.activate(item.session);
  };

  const cancelConflict = () => {
    setMessage(null);
    setMode({ kind: "browse" });
  };

  const onKeyDown = (event: KeyboardEvent) => {
    // The shortcut that opened the palette closes it.
    const own = bindings.find((binding) => binding.command === "openCommandPalette");
    if (own && chordMatches(own.chord, event.nativeEvent)) {
      event.preventDefault();
      event.stopPropagation();
      workbench.closeDialog();
      return;
    }
    const primary = platform === "macos" ? event.metaKey : event.ctrlKey;
    if (event.key === "Enter" && primary && !event.altKey) {
      event.preventDefault();
      startRecording(selected?.item);
      return;
    }
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const move = (index: number) => {
      const target = results[Math.min(Math.max(index, 0), results.length - 1)];
      if (target) setSelectedKey(target.item.key);
    };
    switch (event.key) {
      case "ArrowDown":
        event.preventDefault();
        move(selectedIndex + 1 >= results.length ? 0 : selectedIndex + 1);
        return;
      case "ArrowUp":
        event.preventDefault();
        move(selectedIndex === 0 ? results.length - 1 : selectedIndex - 1);
        return;
      case "PageDown":
        event.preventDefault();
        move(selectedIndex + 8);
        return;
      case "PageUp":
        event.preventDefault();
        move(selectedIndex - 8);
        return;
      case "Enter":
        event.preventDefault();
        choose(selected?.item);
        return;
    }
  };

  const keys = panelKeys(platform);
  const selectedCommand = selected?.item.kind === "command" ? selected.item : undefined;

  return (
    <Modal
      title="Command palette"
      testId="command-palette"
      onClose={workbench.closeDialog}
      variant="panel"
    >
      <div className="palette" onKeyDown={mode.kind === "browse" ? onKeyDown : undefined}>
        <div className="panel-search">
          <SearchIcon size={20} className="panel-search-icon" />
          <input
            ref={input}
            type="text"
            className="panel-search-input"
            data-testid="palette-input"
            data-autofocus
            role="combobox"
            aria-label="Type a command or the name of a session"
            aria-expanded={results.length > 0}
            aria-controls="palette-list"
            aria-autocomplete="list"
            aria-describedby="palette-help"
            aria-activedescendant={selected ? optionId(selected.item) : undefined}
            placeholder="Search for commands and sessions…"
            spellCheck={false}
            autoComplete="off"
            value={query}
            readOnly={mode.kind !== "browse"}
            aria-busy={mode.kind === "recording" || undefined}
            onChange={(event) => {
              if (mode.kind !== "browse") return;
              setQuery(event.target.value);
              setSelectedKey(null);
              setMessage(null);
            }}
          />
        </div>
        {mode.kind === "recording" && (
          <p
            className="panel-status palette-recording"
            role="status"
            data-testid="palette-recording"
          >
            Press the new shortcut for “{COMMAND_LABELS[mode.command]}”… (Esc cancels)
          </p>
        )}
        {mode.kind === "conflict" && (
          <div
            className="panel-status palette-conflict"
            role="alertdialog"
            aria-label="Shortcut already in use"
            data-testid="palette-conflict"
            onKeyDown={(event) => {
              if (event.key === "Escape") {
                event.preventDefault();
                event.stopPropagation();
                cancelConflict();
              }
            }}
          >
            <p>
              <kbd className="keycap">{mode.plan.shown}</kbd> is the shortcut of “
              {mode.plan.otherLabel}”.{" "}
              {mode.plan.previous === null
                ? `Swap: “${mode.plan.otherLabel}” is left without a shortcut.`
                : `Swap: “${mode.plan.otherLabel}” gets ${mode.plan.previous}.`}
            </p>
            <div className="palette-conflict-actions">
              <button
                type="button"
                className="push-button"
                data-testid="palette-cancel"
                onClick={cancelConflict}
              >
                Cancel
              </button>
              <button
                ref={swapButton}
                type="button"
                className="push-button push-button-default"
                data-testid="palette-swap"
                onClick={() => {
                  const { command, plan } = mode;
                  setMode({ kind: "browse" });
                  void apply(command, plan.changes, []);
                }}
              >
                Swap
              </button>
            </div>
          </div>
        )}
        {message && (
          <p
            className="panel-status palette-message"
            data-error={message.error || undefined}
            role={message.error ? "alert" : "status"}
            data-testid="palette-message"
          >
            {message.text}
          </p>
        )}
        <div
          id="palette-list"
          role="listbox"
          aria-label="Commands and sessions"
          className="panel-list"
          data-testid="palette-list"
        >
          {results.length === 0 && (
            <div role="presentation" className="panel-empty" data-testid="palette-empty">
              No command or session matches.
            </div>
          )}
          {groups.map((group) => (
            <div
              key={group.kind}
              role="group"
              aria-labelledby={`palette-group-${group.kind}`}
              className="panel-group"
              data-testid="palette-group"
            >
              <div
                id={`palette-group-${group.kind}`}
                role="presentation"
                className="panel-group-title"
              >
                {group.title}
              </div>
              {group.results.map((result) => (
                <PaletteRow
                  key={result.item.key}
                  result={result}
                  selected={result.item.key === selected?.item.key}
                  recording={recording !== null && result.item.key === `command:${recording}`}
                  onChoose={() => {
                    if (mode.kind === "browse") choose(result.item);
                  }}
                />
              ))}
            </div>
          ))}
        </div>
        <ActionBar
          label="Actions"
          testId="palette-actions"
          actions={[
            {
              keys: keys.enter,
              label: selected?.item.kind === "session" ? "Open" : "Run",
              ariaLabel: selected?.item.kind === "session" ? "Open the session" : "Run the command",
              testId: "palette-run",
              disabled: mode.kind !== "browse" || selected === undefined,
              onSelect: () => {
                choose(selected?.item);
              },
            },
            {
              keys: keys.primaryEnter,
              label: "Change Shortcut",
              ariaLabel: selectedCommand
                ? `Change shortcut of “${selectedCommand.label}”`
                : "Change shortcut",
              testId: "palette-change",
              disabled: mode.kind !== "browse" || selectedCommand === undefined,
              onSelect: () => {
                startRecording(selected?.item);
              },
            },
            {
              keys: keys.escape,
              label: "Close",
              testId: "palette-close",
              onSelect: workbench.closeDialog,
            },
          ]}
        />
        <p className="visually-hidden" id="palette-help">
          Up and Down to move, {keys.enter} to run, {keys.primaryEnter} to change the shortcut,{" "}
          {keys.escape} to close.
        </p>
      </div>
    </Modal>
  );
}

function Highlighted({ text, positions }: { text: string; positions: number[] }) {
  if (positions.length === 0) return <>{text}</>;
  const marked = new Set(positions);
  return (
    <>
      {Array.from(text).map((char, index) =>
        marked.has(index) ? <mark key={index}>{char}</mark> : <span key={index}>{char}</span>,
      )}
    </>
  );
}

function PaletteRow({
  result,
  selected,
  recording,
  onChoose,
}: {
  result: RankedItem;
  selected: boolean;
  recording: boolean;
  onChoose: () => void;
}) {
  const { item, positions } = result;
  return (
    <div
      id={optionId(item)}
      role="option"
      aria-selected={selected}
      className="panel-row"
      data-testid="palette-item"
      data-kind={item.kind}
      data-key={item.key}
      data-recording={recording || undefined}
      onMouseDown={(event) => {
        // The field keeps the keyboard.
        event.preventDefault();
      }}
      onClick={onChoose}
    >
      {item.kind === "session" ? (
        <KindIcon kind={item.sessionKind} />
      ) : (
        <CommandGlyph command={item.command} />
      )}
      {item.kind === "session" && <span className="visually-hidden">Go to session </span>}
      <span className="panel-row-label" dir="auto">
        <Highlighted text={item.label} positions={positions} />
      </span>
      {item.kind === "session" && (
        <span className="panel-row-detail" dir="auto">
          {item.detail}
        </span>
      )}
      {item.shortcut && <kbd className="panel-row-shortcut">{item.shortcut}</kbd>}
    </div>
  );
}

function CommandGlyph({ command }: { command: CommandId }) {
  const Icon = COMMAND_GLYPHS[command];
  return Icon ? <Icon tone="muted" /> : <span className="panel-row-icon" aria-hidden="true" />;
}
