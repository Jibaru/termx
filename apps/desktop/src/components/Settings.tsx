import { type ReactNode, useCallback, useEffect, useState } from "react";

import { chordFromEvent, isComposing, isModifierOnly } from "../config/capture";
import { describeDiagnostic } from "../config/describe";
import {
  actions,
  type ActionField,
  type Field,
  type Section,
  sections,
  valueAt,
} from "../config/schema";
import { formatChord, MENU_ENTRIES, menuShortcuts } from "../keybindings/keybindings";
import { reportError } from "../lib/errorReporting";
import type { ConfigChangeOp, ConfigView, ResolvedTheme, ThemeListing } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { describeCommandError } from "../workspace/describe";
import { useConfigView, useUi, useWorkbench, useWorkbenchContext } from "../workspace/context";
import { Modal } from "./Modal";

/**
 * The settings: `config.toml` as a form. Every section and option comes
 * from the JSON Schema of the file, and every change goes through the Rust
 * side, which writes only the key it changes and refuses a change the file
 * cannot take (the problem is then shown under the option).
 */

const SECTIONS = sections();
const ACTIONS = actions();

/** A description with its `code` spans. */
function Text({ text }: { text: string }) {
  const parts = text.split("`");
  return (
    <>
      {parts.map((part, index) =>
        index % 2 === 1 ? <code key={index}>{part}</code> : <span key={index}>{part}</span>,
      )}
    </>
  );
}

type Problems = Record<string, string | undefined>;

function useChange() {
  const workbench = useWorkbench();
  const [problems, setProblems] = useState<Problems>({});
  const change = useCallback(
    async (key: string, changes: ConfigChangeOp[]) => {
      try {
        const result = await workbench.config.set(changes);
        setProblems((current) => ({
          ...current,
          [key]: result.applied
            ? undefined
            : result.problems.map((problem) => problem.message).join(" "),
        }));
      } catch (error) {
        reportError("settings", error);
        workbench.notify(describeCommandError(error));
      }
    },
    [workbench],
  );
  const say = useCallback((key: string, message: string | undefined) => {
    setProblems((current) => ({ ...current, [key]: message }));
  }, []);
  return { problems, change, say };
}

export function SettingsDialog() {
  const workbench = useWorkbench();
  const view = useConfigView();
  const { dialog } = useUi();
  const asked = dialog.kind === "settings" ? dialog.section : undefined;
  const [current, setCurrent] = useState(
    SECTIONS.find((candidate) => candidate.key === asked)?.key ?? SECTIONS[0]?.key ?? "theme",
  );
  const { problems, change, say } = useChange();
  const section = SECTIONS.find((candidate) => candidate.key === current) ?? SECTIONS[0];

  return (
    <Modal title="Settings" testId="settings" onClose={workbench.closeDialog} wide>
      <div className="settings-file">
        <span className="settings-path" title={view?.path}>
          {view?.available ? view.path : "No configuration folder: the defaults are in use."}
        </span>
        <button
          type="button"
          className="button button-small"
          data-testid="settings-open-file"
          disabled={!view?.available}
          onClick={workbench.openConfigFile}
        >
          Open config file
        </button>
        <button
          type="button"
          className="button button-small"
          data-testid="settings-reveal-themes"
          disabled={!view?.available}
          onClick={workbench.revealThemesFolder}
        >
          Reveal themes folder
        </button>
      </div>
      {view && <FileProblems view={view} />}
      <div className="settings-body">
        <nav className="settings-nav" aria-label="Sections">
          {SECTIONS.map((candidate) => (
            <button
              key={candidate.key}
              type="button"
              className="settings-nav-item"
              aria-current={candidate.key === current ? "page" : undefined}
              data-testid={`settings-section-${candidate.key}`}
              onClick={() => {
                setCurrent(candidate.key);
              }}
            >
              {candidate.title}
            </button>
          ))}
        </nav>
        <div className="settings-content" data-testid="settings-content">
          {section && view && (
            <SectionView
              section={section}
              view={view}
              problems={problems}
              change={change}
              say={say}
            />
          )}
          {!view && <p className="modal-text">Reading the configuration…</p>}
        </div>
      </div>
    </Modal>
  );
}

function FileProblems({ view }: { view: ConfigView }) {
  const all = [...view.errors, ...view.warnings];
  if (all.length === 0) return null;
  return (
    <div className="settings-problems" data-testid="settings-problems">
      {view.errors.length > 0 && (
        <p className="form-error">
          The file has an error, so termx keeps the previous settings until it is fixed.
        </p>
      )}
      <ul>
        {all.map((problem, index) => (
          <li key={index} data-severity={problem.severity}>
            {describeDiagnostic(problem)}
          </li>
        ))}
      </ul>
    </div>
  );
}

interface SectionProps {
  section: Section;
  view: ConfigView;
  problems: Problems;
  change: (key: string, changes: ConfigChangeOp[]) => Promise<void>;
  say: (key: string, message: string | undefined) => void;
}

function SectionView({ section, view, problems, change, say }: SectionProps) {
  return (
    <section className="settings-section" aria-label={section.title}>
      <h3 className="settings-section-title">{section.title}</h3>
      {section.description && (
        <p className="settings-description">
          <Text text={section.description} />
        </p>
      )}
      {section.key === "theme" && (
        <ThemePicker view={view} problem={problems.theme} change={change} />
      )}
      {section.key === "keybindings" && (
        <KeybindingsEditor view={view} problems={problems} change={change} say={say} />
      )}
      {section.key !== "theme" &&
        section.fields.map((field) => (
          <FieldRow
            key={field.path}
            field={field}
            view={view}
            problem={problems[field.path]}
            change={change}
            say={say}
          />
        ))}
    </section>
  );
}

function fileProblem(view: ConfigView, key: string): string | undefined {
  return [...view.errors, ...view.warnings].find((problem) => problem.key === key)?.message;
}

interface FieldProps {
  field: Field;
  view: ConfigView;
  problem: string | undefined;
  change: (key: string, changes: ConfigChangeOp[]) => Promise<void>;
  say: (key: string, message: string | undefined) => void;
}

function FieldRow({ field, view, problem, change, say }: FieldProps) {
  const value = valueAt(view.effective.config, field.path);
  const isSet = view.setKeys.includes(field.path);
  const id = `setting-${field.path.replace(/\./g, "-")}`;
  const set = (next: unknown) => {
    void change(field.path, [{ op: "set", key: field.path, value: next }]);
  };
  const shown = problem ?? fileProblem(view, field.path);
  return (
    <div className="setting" data-testid={id} data-set={isSet || undefined}>
      <div className="setting-head">
        <label className="setting-label" htmlFor={id}>
          {field.title}
        </label>
        {isSet && (
          <button
            type="button"
            className="button button-small"
            aria-label={`Reset ${field.title} to the default`}
            data-testid={`${id}-reset`}
            onClick={() => {
              void change(field.path, [{ op: "unset", key: field.path }]);
            }}
          >
            Reset to default
          </button>
        )}
      </div>
      <Control id={id} field={field} value={value} set={set} say={say} />
      {field.description && (
        <p className="settings-description">
          <Text text={field.description} />
        </p>
      )}
      {shown && (
        <p className="form-error" role="alert" data-testid={`${id}-problem`}>
          {shown}
        </p>
      )}
    </div>
  );
}

interface ControlProps {
  id: string;
  field: Field;
  value: unknown;
  set: (value: unknown) => void;
  say: (key: string, message: string | undefined) => void;
}

function Control({ id, field, value, set, say }: ControlProps) {
  switch (field.kind) {
    case "boolean":
      return (
        <input
          id={id}
          type="checkbox"
          className="setting-checkbox"
          checked={value === true}
          onChange={(event) => {
            set(event.target.checked);
          }}
        />
      );
    case "choice":
      return (
        <select
          id={id}
          className="text-input"
          value={typeof value === "string" ? value : ""}
          onChange={(event) => {
            set(event.target.value);
          }}
        >
          {field.choices.map((choice) => (
            <option key={choice.value} value={choice.value} title={choice.description}>
              {choice.description ? `${choice.value}: ${choice.description}` : choice.value}
            </option>
          ))}
        </select>
      );
    case "integer":
    case "number":
      return <NumberInput id={id} field={field} value={value} set={set} say={say} />;
    case "list":
      return (
        <DraftInput
          id={id}
          multiline
          value={Array.isArray(value) ? value.join("\n") : ""}
          commit={(text) => {
            set(
              text
                .split("\n")
                .map((line) => line.trim())
                .filter((line) => line !== ""),
            );
          }}
        />
      );
    default:
      return (
        <DraftInput
          id={id}
          value={typeof value === "string" ? value : ""}
          commit={(text) => {
            set(text);
          }}
        />
      );
  }
}

/** A text field that is written when it loses the focus or on Enter. */
function DraftInput({
  id,
  value,
  commit,
  multiline = false,
}: {
  id: string;
  value: string;
  commit: (text: string) => void;
  multiline?: boolean;
}) {
  const [draft, setDraft] = useState(value);
  const [shown, setShown] = useState(value);
  // The file changed while the field shows it: show the new value.
  if (value !== shown) {
    setShown(value);
    setDraft(value);
  }
  const done = () => {
    if (draft !== value) commit(draft);
  };
  if (multiline) {
    return (
      <textarea
        id={id}
        className="text-input setting-list"
        rows={3}
        value={draft}
        placeholder="One per line"
        onChange={(event) => {
          setDraft(event.target.value);
        }}
        onBlur={done}
      />
    );
  }
  return (
    <input
      id={id}
      type="text"
      className="text-input"
      value={draft}
      onChange={(event) => {
        setDraft(event.target.value);
      }}
      onBlur={done}
      onKeyDown={(event) => {
        if (event.key === "Enter") done();
      }}
    />
  );
}

function NumberInput({ id, field, value, set, say }: ControlProps) {
  const text = typeof value === "number" ? String(value) : "";
  const range =
    field.minimum !== undefined && field.maximum !== undefined
      ? `From ${String(field.minimum)} to ${String(field.maximum)}.`
      : "";
  return (
    <DraftInputNumber
      id={id}
      value={text}
      min={field.minimum}
      max={field.maximum}
      step={field.kind === "integer" ? 1 : 0.1}
      commit={(draft) => {
        const number = Number(draft);
        const whole = field.kind !== "integer" || Number.isInteger(number);
        const inRange =
          (field.minimum === undefined || number >= field.minimum) &&
          (field.maximum === undefined || number <= field.maximum);
        if (draft.trim() === "" || !Number.isFinite(number) || !whole || !inRange) {
          say(
            field.path,
            `Expected ${field.kind === "integer" ? "a whole number" : "a number"}. ${range}`,
          );
          return;
        }
        say(field.path, undefined);
        set(number);
      }}
    />
  );
}

function DraftInputNumber({
  id,
  value,
  min,
  max,
  step,
  commit,
}: {
  id: string;
  value: string;
  min: number | undefined;
  max: number | undefined;
  step: number;
  commit: (text: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  const [shown, setShown] = useState(value);
  if (value !== shown) {
    setShown(value);
    setDraft(value);
  }
  const done = () => {
    if (draft !== value) commit(draft);
  };
  return (
    <input
      id={id}
      type="number"
      className="text-input setting-number"
      value={draft}
      min={min}
      max={max}
      step={step}
      onChange={(event) => {
        setDraft(event.target.value);
      }}
      onBlur={done}
      onKeyDown={(event) => {
        if (event.key === "Enter") done();
      }}
    />
  );
}

// --- Themes ------------------------------------------------------------------

const SWATCH_ROLES = [
  "bg",
  "surface",
  "text",
  "accent",
  "attention",
  "success",
  "danger",
  "warning",
];
const TERMINAL_ROLES = ["red", "green", "yellow", "blue", "magenta", "cyan"];

function Swatches({ theme }: { theme: ResolvedTheme }) {
  return (
    <span
      className="theme-preview"
      aria-hidden="true"
      style={{ backgroundColor: theme.terminal.background, color: theme.terminal.foreground }}
    >
      <span className="theme-preview-ui">
        {SWATCH_ROLES.map((role) => (
          <span key={role} className="theme-swatch" style={{ backgroundColor: theme.ui[role] }} />
        ))}
      </span>
      <span className="theme-preview-terminal">
        <span>$</span>
        {TERMINAL_ROLES.map((role) => (
          <span key={role} style={{ color: theme.terminal[role] }}>
            ■
          </span>
        ))}
      </span>
    </span>
  );
}

function ThemePicker({
  view,
  problem,
  change,
}: {
  view: ConfigView;
  problem: string | undefined;
  change: (key: string, changes: ConfigChangeOp[]) => Promise<void>;
}) {
  const workbench = useWorkbench();
  const [listings, setListings] = useState<ThemeListing[] | null>(null);
  useEffect(() => {
    let live = true;
    workbench.config.backend.listThemes().then(
      (found) => {
        if (live) setListings(found);
      },
      (error: unknown) => {
        reportError("settings-themes", error);
      },
    );
    return () => {
      live = false;
    };
    // Read again after each change of the files: a theme may have appeared.
  }, [workbench, view.generation]);
  const chosen = view.effective.config.theme;
  const choose = (theme: string) => {
    void change("theme", [{ op: "set", key: "theme", value: theme }]);
  };
  const builtin = (id: string) => listings?.find((listing) => listing.id === id)?.theme ?? null;
  const dark = builtin("termx-dark");
  const light = builtin("termx-light");
  const options: { id: string; name: string; preview: ReactNode; error: string | null }[] = [
    {
      id: "system",
      name: "System",
      preview:
        dark && light ? (
          <span className="theme-preview-pair">
            <Swatches theme={dark} />
            <Swatches theme={light} />
          </span>
        ) : null,
      error: null,
    },
    ...(listings ?? []).map((listing) => ({
      id: listing.id,
      name: listing.theme?.name ?? listing.id,
      preview: listing.theme ? <Swatches theme={listing.theme} /> : null,
      error: listing.error,
    })),
  ];
  const shown = problem ?? fileProblem(view, "theme");
  return (
    <div className="setting">
      <div className="setting-head">
        <span className="setting-label" id="theme-label">
          Theme
        </span>
        {view.setKeys.includes("theme") && (
          <button
            type="button"
            className="button button-small"
            aria-label="Reset Theme to the default"
            onClick={() => {
              void change("theme", [{ op: "unset", key: "theme" }]);
            }}
          >
            Reset to default
          </button>
        )}
      </div>
      <div className="theme-options" role="radiogroup" aria-labelledby="theme-label">
        {options.map((option) => (
          <label
            key={option.id}
            className="theme-option"
            data-checked={chosen === option.id || undefined}
            data-testid={`theme-${option.id}`}
          >
            <input
              type="radio"
              name="theme"
              value={option.id}
              checked={chosen === option.id}
              disabled={option.error !== null}
              onChange={() => {
                choose(option.id);
              }}
            />
            {option.preview}
            <span className="theme-name">{option.name}</span>
            {option.error && <span className="form-error">{option.error}</span>}
          </label>
        ))}
      </div>
      {shown && (
        <p className="form-error" role="alert" data-testid="setting-theme-problem">
          {shown}
        </p>
      )}
    </div>
  );
}

// --- Key bindings --------------------------------------------------------

function KeybindingsEditor({
  view,
  problems,
  change,
  say,
}: {
  view: ConfigView;
  problems: Problems;
  change: (key: string, changes: ConfigChangeOp[]) => Promise<void>;
  say: (key: string, message: string | undefined) => void;
}) {
  const { workbench, platform, bindings } = useWorkbenchContext();
  const [capturing, setCapturing] = useState<string | null>(null);

  // While a chord is pressed, the menu bar of macOS must not take it.
  useEffect(() => {
    if (capturing === null || platform !== "macos") return;
    const backend = workbench.workspace.backend;
    const none = MENU_ENTRIES.map(({ command }) => ({ command, accelerator: null }));
    backend.setMenuShortcuts(none).catch((error: unknown) => {
      reportError("settings-menu", error);
    });
    return () => {
      backend.setMenuShortcuts(menuShortcuts(bindings)).catch((error: unknown) => {
        reportError("settings-menu", error);
      });
    };
  }, [capturing, platform, bindings, workbench]);

  useEffect(() => {
    if (capturing === null) return;
    const action = capturing;
    const onKeyDown = (event: KeyboardEvent) => {
      // An input method composing a character (dead keys, Japanese,
      // Chinese...) is not a chord: its keys are left to it.
      if (isComposing(event)) return;
      event.preventDefault();
      event.stopPropagation();
      if (isModifierOnly(event)) return;
      const plain = !event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
      if (event.code === "Escape" && plain) {
        setCapturing(null);
        return;
      }
      const chord = chordFromEvent(event, platform);
      setCapturing(null);
      if (chord === null) {
        say(`keybindings.${action}`, "termx does not know this key: choose another one.");
        return;
      }
      void change(`keybindings.${action}`, [
        { op: "set", key: `keybindings.${action}`, value: chord },
      ]);
    };
    window.addEventListener("keydown", onKeyDown, true);
    return () => {
      window.removeEventListener("keydown", onKeyDown, true);
    };
  }, [capturing, platform, change, say]);

  return (
    <table className="keybindings" data-testid="keybindings">
      <thead>
        <tr>
          <th scope="col">Action</th>
          <th scope="col">Key</th>
          <th scope="col">
            <span className="visually-hidden">Change</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {ACTIONS.map((action) => (
          <ActionRow
            key={action.key}
            action={action}
            view={view}
            platform={platform}
            capturing={capturing === action.key}
            problem={
              problems[`keybindings.${action.key}`] ??
              fileProblem(view, `keybindings.${action.key}`)
            }
            capture={() => {
              say(`keybindings.${action.key}`, undefined);
              setCapturing(action.key);
            }}
            change={change}
          />
        ))}
      </tbody>
    </table>
  );
}

function ActionRow({
  action,
  view,
  platform,
  capturing,
  problem,
  capture,
  change,
}: {
  action: ActionField;
  view: ConfigView;
  platform: Platform;
  capturing: boolean;
  problem: string | undefined;
  capture: () => void;
  change: (key: string, changes: ConfigChangeOp[]) => Promise<void>;
}) {
  const key = `keybindings.${action.key}`;
  const chord = view.effective.keybindings[action.command] ?? null;
  const isSet = view.setKeys.includes(key);
  const shown = chord ? formatChord(chord, platform) : "None";
  const fallback = action.defaults[platform] ?? "none";
  return (
    <tr data-testid={`binding-${action.key}`} data-set={isSet || undefined}>
      <th scope="row" className="binding-action">
        {action.title}
        {action.scope === "outside-terminal" && (
          <span className="settings-description"> (outside the terminal)</span>
        )}
        {problem && (
          <span className="form-error binding-problem" role="alert">
            {problem}
          </span>
        )}
      </th>
      <td>
        <kbd className="binding-chord" title={`Default: ${fallback}`}>
          {shown}
        </kbd>
      </td>
      <td className="binding-actions">
        <button
          type="button"
          className="button button-small"
          data-testid={`binding-${action.key}-change`}
          aria-label={`Change the key of ${action.title}`}
          data-capturing={capturing || undefined}
          onClick={capture}
        >
          {capturing ? "Press keys… (Esc cancels)" : "Change"}
        </button>
        {chord && (
          <button
            type="button"
            className="button button-small"
            aria-label={`Remove the key of ${action.title}`}
            onClick={() => {
              void change(key, [{ op: "set", key, value: "none" }]);
            }}
          >
            Remove
          </button>
        )}
        {isSet && (
          <button
            type="button"
            className="button button-small"
            aria-label={`Reset the key of ${action.title} to the default`}
            data-testid={`binding-${action.key}-reset`}
            onClick={() => {
              void change(key, [{ op: "unset", key }]);
            }}
          >
            Reset
          </button>
        )}
      </td>
    </tr>
  );
}
