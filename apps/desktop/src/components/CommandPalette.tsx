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
import { buildSidebar } from "../workspace/grouping";
import { type PaletteItem, paletteItems, type RankedItem, searchPalette } from "../palette/search";
import { planRebind, type RebindPlan } from "../palette/rebind";
import { describeCommandError } from "../workspace/describe";
import { useConfigView, useWorkbenchContext, useWorkspace } from "../workspace/context";
import { Modal } from "./Modal";

/** What the palette is doing. */
type Mode =
  | { kind: "browse" }
  /** Waiting for the new chord of `command`. */
  | { kind: "recording"; command: CommandId }
  /** The chord pressed is another command's: swap, or cancel. */
  | { kind: "conflict"; command: CommandId; plan: Extract<RebindPlan, { kind: "conflict" }> };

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
  const workspace = useWorkspace();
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
  const items = useMemo(
    () => paletteItems(bindings, platform, sessions),
    [bindings, platform, sessions],
  );
  const results = useMemo(() => searchPalette(items, query), [items, query]);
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

  const changeKey = platform === "macos" ? "⌘↵" : "Ctrl+Enter";

  return (
    <Modal title="Command palette" testId="command-palette" onClose={workbench.closeDialog}>
      <div className="palette" onKeyDown={mode.kind === "browse" ? onKeyDown : undefined}>
        <input
          ref={input}
          type="text"
          className="palette-input"
          data-testid="palette-input"
          data-autofocus
          role="combobox"
          aria-label="Type a command or the name of a session"
          aria-expanded={results.length > 0}
          aria-controls="palette-list"
          aria-autocomplete="list"
          aria-describedby="palette-help"
          aria-activedescendant={selected ? optionId(selected.item) : undefined}
          placeholder="Type a command or a session…"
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
        {mode.kind === "recording" && (
          <p className="palette-recording" role="status" data-testid="palette-recording">
            Press the new shortcut for “{COMMAND_LABELS[mode.command]}”… (Esc cancels)
          </p>
        )}
        {mode.kind === "conflict" && (
          <div
            className="palette-conflict"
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
              <kbd>{mode.plan.shown}</kbd> is the shortcut of “{mode.plan.otherLabel}”.{" "}
              {mode.plan.previous === null
                ? `Swap: “${mode.plan.otherLabel}” is left without a shortcut.`
                : `Swap: “${mode.plan.otherLabel}” gets ${mode.plan.previous}.`}
            </p>
            <div className="palette-conflict-actions">
              <button
                ref={swapButton}
                type="button"
                className="button button-primary button-small"
                data-testid="palette-swap"
                onClick={() => {
                  const { command, plan } = mode;
                  setMode({ kind: "browse" });
                  void apply(command, plan.changes, []);
                }}
              >
                Swap
              </button>
              <button
                type="button"
                className="button button-small"
                data-testid="palette-cancel"
                onClick={cancelConflict}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
        {message && (
          <p
            className={message.error ? "form-error palette-message" : "palette-message"}
            role={message.error ? "alert" : "status"}
            data-testid="palette-message"
          >
            {message.text}
          </p>
        )}
        <ul
          id="palette-list"
          role="listbox"
          aria-label="Commands and sessions"
          className="palette-list"
          data-testid="palette-list"
        >
          {results.length === 0 && (
            <li role="presentation" className="palette-empty" data-testid="palette-empty">
              No command or session matches.
            </li>
          )}
          {results.map((result) => (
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
        </ul>
        <div className="palette-actions">
          <button
            type="button"
            className="button button-small"
            data-testid="palette-change"
            disabled={mode.kind !== "browse" || selected?.item.kind !== "command"}
            onMouseDown={(event) => {
              // The field keeps the keyboard.
              event.preventDefault();
            }}
            onClick={() => {
              startRecording(selected?.item);
            }}
          >
            Change shortcut{selected?.item.kind === "command" ? ` of “${selected.item.label}”` : ""}{" "}
            <kbd className="palette-item-shortcut">{changeKey}</kbd>
          </button>
        </div>
        <p className="modal-text palette-help" id="palette-help">
          ↑ ↓ to move, Enter to run, {changeKey} to change the shortcut, Esc to close.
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
    <li
      id={optionId(item)}
      role="option"
      aria-selected={selected}
      className="palette-item"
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
      {item.kind === "session" && <span className="palette-item-kind">Go to session</span>}
      <span className="palette-item-label" dir="auto">
        <Highlighted text={item.label} positions={positions} />
      </span>
      {item.kind === "session" && (
        <span className="palette-item-detail" dir="auto">
          {item.detail}
        </span>
      )}
      {item.kind === "command" && item.shortcut && (
        <kbd className="palette-item-shortcut">{item.shortcut}</kbd>
      )}
    </li>
  );
}
