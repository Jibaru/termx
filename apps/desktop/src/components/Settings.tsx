import {
  type KeyboardEvent as ReactKeyboardEvent,
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";

import { chordFromEvent, isComposing, isModifierOnly } from "../config/capture";
import { describeDiagnostic } from "../config/describe";
import {
  actions,
  type ActionField,
  type Field,
  type Section,
  isSegmented,
  searchSettings,
  sections,
  stepOf,
  valueAt,
} from "../config/schema";
import type { GlyphProps } from "../icons/Glyph";
import {
  AppearanceIcon,
  BellIcon,
  ChevronDownIcon,
  ChevronUpDownIcon,
  GearIcon,
  KeyboardIcon,
  ListIcon,
  PencilIcon,
  PlugIcon,
  PreviewPaneIcon,
  SearchIcon,
  SidebarIcon,
  SparkIcon,
  StackIcon,
  TerminalIcon,
  TextIcon,
  UpdateIcon,
} from "../icons/glyphs";
import { formatChord, MENU_ENTRIES, menuShortcuts } from "../keybindings/keybindings";
import { reportError } from "../lib/errorReporting";
import type { ConfigChangeOp, ConfigView, ResolvedTheme, ThemeListing } from "../lib/ipc";
import type { Platform } from "../lib/platform";
import { describeCommandError } from "../workspace/describe";
import { useConfigView, useUi, useWorkbench, useWorkbenchContext } from "../workspace/context";
import { Modal } from "./Modal";

/**
 * The settings: `config.toml` as a window in the manner of System
 * Settings. Every section and option comes from the JSON Schema of the
 * file: the sections are a list on the left, with a glyph each and a
 * search above them, and the options of the one chosen are rows of an
 * inset group on the right, each a label and a control of its kind (a
 * switch, a pop-up button, a segmented control, a field with a stepper).
 * Every change goes through the Rust side, which writes only the key it
 * changes and refuses a change the file cannot take (the problem is then
 * shown under the option).
 */

const SECTIONS = sections();
const ACTIONS = actions();

/** The glyph of each section of the schema; a gear for one it adds later. */
const SECTION_GLYPHS: Record<string, (props: GlyphProps) => ReactNode> = {
  theme: AppearanceIcon,
  font: TextIcon,
  terminal: TerminalIcon,
  shell: TerminalIcon,
  sessions: StackIcon,
  sidebar: SidebarIcon,
  preview: PreviewPaneIcon,
  alerts: BellIcon,
  claude: SparkIcon,
  mcp: PlugIcon,
  editor: PencilIcon,
  keybindings: KeyboardIcon,
  log: ListIcon,
  updates: UpdateIcon,
};

function SectionGlyph({ section }: { section: string }) {
  const Icon = SECTION_GLYPHS[section] ?? GearIcon;
  return (
    <span className="settings-nav-glyph" data-section={section} aria-hidden="true">
      <Icon size={12} />
    </span>
  );
}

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
type Change = (key: string, changes: ConfigChangeOp[]) => Promise<void>;
type Say = (key: string, message: string | undefined) => void;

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
  const [chosen, setChosen] = useState(
    SECTIONS.find((candidate) => candidate.key === asked)?.key ?? SECTIONS[0]?.key ?? "theme",
  );
  const [query, setQuery] = useState("");
  const { problems, change, say } = useChange();
  const found = useMemo(() => searchSettings(SECTIONS, ACTIONS, query), [query]);
  const shown = SECTIONS.filter((candidate) => found.has(candidate.key));
  // The section chosen, or the first one the search finds once it hides it.
  const section = found.has(chosen)
    ? SECTIONS.find((candidate) => candidate.key === chosen)
    : shown[0];
  const only = section ? found.get(section.key) : undefined;

  return (
    <Modal title="Settings" testId="settings" onClose={workbench.closeDialog} variant="window">
      <div className="settings-window">
        <nav className="settings-sidebar" aria-label="Sections">
          <div className="settings-search">
            <SearchIcon size={12} className="settings-search-icon" />
            <input
              type="search"
              className="settings-search-input"
              data-testid="settings-search"
              aria-label="Search the settings"
              placeholder="Search"
              spellCheck={false}
              autoComplete="off"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
              }}
            />
          </div>
          <div className="settings-nav">
            {shown.map((candidate) => (
              <button
                key={candidate.key}
                type="button"
                className="settings-nav-item"
                aria-current={candidate.key === section?.key ? "page" : undefined}
                data-testid={`settings-section-${candidate.key}`}
                onClick={() => {
                  setChosen(candidate.key);
                }}
              >
                <SectionGlyph section={candidate.key} />
                <span className="settings-nav-title">{candidate.title}</span>
              </button>
            ))}
            {shown.length === 0 && (
              <p className="settings-nav-empty" data-testid="settings-search-empty">
                No Results
              </p>
            )}
          </div>
        </nav>
        <div className="settings-pane">
          <header className="settings-header">
            <h2 className="settings-title">{section?.title ?? "Settings"}</h2>
          </header>
          <div className="settings-content" data-testid="settings-content">
            {view && <FileProblems view={view} />}
            {section && view && (
              <SectionView
                section={section}
                only={only === "all" ? undefined : only}
                view={view}
                problems={problems}
                change={change}
                say={say}
              />
            )}
            {!view && <p className="form-help">Reading the configuration…</p>}
          </div>
          <footer className="settings-file">
            <span className="settings-path" title={view?.path}>
              {view?.available ? view.path : "No configuration folder: the defaults are in use."}
            </span>
            <button
              type="button"
              className="push-button"
              data-testid="settings-reveal-themes"
              disabled={!view?.available}
              onClick={workbench.revealThemesFolder}
            >
              Reveal Themes Folder
            </button>
            <button
              type="button"
              className="push-button"
              data-testid="settings-open-file"
              disabled={!view?.available}
              onClick={workbench.openConfigFile}
            >
              Open Config File
            </button>
          </footer>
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
  /** The keys a search found in it; all of them without. */
  only: Set<string> | undefined;
  view: ConfigView;
  problems: Problems;
  change: Change;
  say: Say;
}

function SectionView({ section, only, view, problems, change, say }: SectionProps) {
  const fields =
    section.key === "theme"
      ? []
      : section.fields.filter((field) => only === undefined || only.has(field.path));
  return (
    <section className="settings-section" aria-label={section.title}>
      {section.key === "theme" && (
        <ThemePicker view={view} problem={problems.theme} change={change} />
      )}
      {section.key === "keybindings" && (
        <KeybindingsEditor view={view} only={only} problems={problems} change={change} say={say} />
      )}
      {fields.length > 0 && (
        <div className="form-group">
          {fields.map((field) => (
            <FieldRow
              key={field.path}
              field={field}
              view={view}
              problem={problems[field.path]}
              change={change}
              say={say}
            />
          ))}
        </div>
      )}
      {section.description && (
        <p className="form-help settings-description">
          <Text text={section.description} />
        </p>
      )}
    </section>
  );
}

function fileProblem(view: ConfigView, key: string): string | undefined {
  return [...view.errors, ...view.warnings].find((problem) => problem.key === key)?.message;
}

/** The small button of a row that puts its option back to the default. */
function ResetButton({
  label,
  testId,
  onReset,
}: {
  label: string;
  testId?: string;
  onReset: () => void;
}) {
  return (
    <button
      type="button"
      className="form-reset"
      aria-label={`Reset ${label} to the default`}
      title="Reset to the default"
      data-testid={testId}
      onClick={onReset}
    >
      Reset
    </button>
  );
}

interface FieldProps {
  field: Field;
  view: ConfigView;
  problem: string | undefined;
  change: Change;
  say: Say;
}

function FieldRow({ field, view, problem, change, say }: FieldProps) {
  const value = valueAt(view.effective.config, field.path);
  const isSet = view.setKeys.includes(field.path);
  const id = `setting-${field.path.replace(/\./g, "-")}`;
  const set = (next: unknown) => {
    void change(field.path, [{ op: "set", key: field.path, value: next }]);
  };
  const shown = problem ?? fileProblem(view, field.path);
  const segmented = isSegmented(field);
  // What the choice made means, under the description of the option.
  const meaning =
    field.kind === "choice"
      ? field.choices.find((choice) => choice.value === value)?.description
      : undefined;
  return (
    <div className="form-row" data-testid={id} data-set={isSet || undefined} data-kind={field.kind}>
      <div className="form-row-text">
        {segmented ? (
          <span className="form-row-label" id={`${id}-label`}>
            {field.title}
          </span>
        ) : (
          <label className="form-row-label" htmlFor={id}>
            {field.title}
          </label>
        )}
        {(field.description || meaning) && (
          <p className="form-row-help" id={`${id}-help`}>
            {field.description && <Text text={field.description} />}
            {meaning && (
              <span className="form-row-meaning">
                {field.description ? " " : ""}
                {meaning}
              </span>
            )}
          </p>
        )}
      </div>
      <div className="form-row-control">
        {isSet && (
          <ResetButton
            label={field.title}
            testId={`${id}-reset`}
            onReset={() => {
              void change(field.path, [{ op: "unset", key: field.path }]);
            }}
          />
        )}
        <Control id={id} field={field} value={value} set={set} say={say} />
      </div>
      {shown && (
        <p className="form-error form-row-problem" role="alert" data-testid={`${id}-problem`}>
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
  say: Say;
}

function Control({ id, field, value, set, say }: ControlProps) {
  switch (field.kind) {
    case "boolean":
      return (
        <input
          id={id}
          type="checkbox"
          role="switch"
          className="switch"
          aria-describedby={field.description ? `${id}-help` : undefined}
          checked={value === true}
          onChange={(event) => {
            set(event.target.checked);
          }}
        />
      );
    case "choice":
      if (isSegmented(field)) {
        return (
          <Segmented
            id={id}
            labelledBy={`${id}-label`}
            choices={field.choices}
            value={typeof value === "string" ? value : ""}
            choose={set}
          />
        );
      }
      return (
        <span className="popup-button">
          <select
            id={id}
            className="popup-select"
            value={typeof value === "string" ? value : ""}
            onChange={(event) => {
              set(event.target.value);
            }}
          >
            {field.choices.map((choice) => (
              <option key={choice.value} value={choice.value} title={choice.description}>
                {choice.value}
              </option>
            ))}
          </select>
          <ChevronUpDownIcon size={12} className="popup-chevrons" />
        </span>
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

/**
 * NSSegmentedControl for a choice of two or three: a radio group, one tab
 * stop, the arrows move the choice as in any radio group.
 */
function Segmented({
  id,
  labelledBy,
  choices,
  value,
  choose,
}: {
  id: string;
  labelledBy: string;
  choices: Field["choices"];
  value: string;
  choose: (value: string) => void;
}) {
  const group = useRef<HTMLDivElement>(null);
  const index = choices.findIndex((choice) => choice.value === value);
  const onKeyDown = (event: ReactKeyboardEvent) => {
    const step =
      event.key === "ArrowRight" || event.key === "ArrowDown"
        ? 1
        : event.key === "ArrowLeft" || event.key === "ArrowUp"
          ? -1
          : 0;
    if (step === 0) return;
    event.preventDefault();
    const next = choices[(Math.max(index, 0) + step + choices.length) % choices.length];
    if (!next) return;
    choose(next.value);
    group.current?.querySelector<HTMLElement>(`[data-value="${CSS.escape(next.value)}"]`)?.focus();
  };
  return (
    <div
      ref={group}
      id={id}
      role="radiogroup"
      aria-labelledby={labelledBy}
      className="segmented form-segmented"
      onKeyDown={onKeyDown}
    >
      {choices.map((choice, position) => {
        const checked = choice.value === value;
        return (
          <button
            key={choice.value}
            type="button"
            role="radio"
            aria-checked={checked}
            data-value={choice.value}
            data-checked={checked || undefined}
            className="segment form-segment"
            title={choice.description || undefined}
            tabIndex={checked || (index === -1 && position === 0) ? 0 : -1}
            onClick={() => {
              if (!checked) choose(choice.value);
            }}
          >
            {choice.value}
          </button>
        );
      })}
    </div>
  );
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
        className="form-field form-list"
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
      className="form-field"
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
  const step = stepOf(field);
  const nudge = (direction: 1 | -1) => {
    const base =
      typeof value === "number" ? value : typeof field.default === "number" ? field.default : 0;
    let next = Math.round((base + direction * step) / step) * step;
    // Clear the dust of binary fractions: 1.2000000000000002.
    next = Number(next.toFixed(step < 1 ? 1 : 0));
    if (field.minimum !== undefined) next = Math.max(field.minimum, next);
    if (field.maximum !== undefined) next = Math.min(field.maximum, next);
    if (next === value) return;
    say(field.path, undefined);
    set(next);
  };
  return (
    <span className="form-number">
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
      <span className="stepper">
        <button
          type="button"
          className="stepper-button stepper-up"
          tabIndex={-1}
          aria-label={`Increase ${field.title}`}
          data-testid={`${id}-increase`}
          disabled={
            typeof value === "number" && field.maximum !== undefined && value >= field.maximum
          }
          onClick={() => {
            nudge(1);
          }}
        >
          <ChevronDownIcon size={12} />
        </button>
        <button
          type="button"
          className="stepper-button stepper-down"
          tabIndex={-1}
          aria-label={`Decrease ${field.title}`}
          data-testid={`${id}-decrease`}
          disabled={
            typeof value === "number" && field.minimum !== undefined && value <= field.minimum
          }
          onClick={() => {
            nudge(-1);
          }}
        >
          <ChevronDownIcon size={12} />
        </button>
      </span>
    </span>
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
      className="form-field form-number-field"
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
    <div className="form-group" data-testid="setting-theme">
      <div className="form-row form-row-stacked">
        <div className="form-row-text">
          <span className="form-row-label" id="theme-label">
            Theme
          </span>
        </div>
        <div className="form-row-control">
          {view.setKeys.includes("theme") && (
            <ResetButton
              label="Theme"
              onReset={() => {
                void change("theme", [{ op: "unset", key: "theme" }]);
              }}
            />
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
                className="visually-hidden"
                value={option.id}
                checked={chosen === option.id}
                disabled={option.error !== null}
                onChange={() => {
                  choose(option.id);
                }}
              />
              <span className="theme-tile">{option.preview}</span>
              <span className="theme-name">{option.name}</span>
              {option.error && <span className="form-error">{option.error}</span>}
            </label>
          ))}
        </div>
        {shown && (
          <p
            className="form-error form-row-problem"
            role="alert"
            data-testid="setting-theme-problem"
          >
            {shown}
          </p>
        )}
      </div>
    </div>
  );
}

// --- Key bindings --------------------------------------------------------

function KeybindingsEditor({
  view,
  only,
  problems,
  change,
  say,
}: {
  view: ConfigView;
  /** The keys a search found; all of them without. */
  only: Set<string> | undefined;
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

  const shownActions = ACTIONS.filter(
    (action) => only === undefined || only.has(`keybindings.${action.key}`),
  );
  return (
    <table className="form-group keybindings" data-testid="keybindings">
      <thead className="visually-hidden">
        <tr>
          <th scope="col">Action</th>
          <th scope="col">Key</th>
          <th scope="col">Change</th>
        </tr>
      </thead>
      <tbody>
        {shownActions.map((action) => (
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
    <tr className="binding-row" data-testid={`binding-${action.key}`} data-set={isSet || undefined}>
      <th scope="row" className="binding-action">
        {action.title}
        {action.scope === "outside-terminal" && (
          <span className="binding-scope"> (outside the terminal)</span>
        )}
        {problem && (
          <span className="form-error binding-problem" role="alert">
            {problem}
          </span>
        )}
      </th>
      <td className="binding-key">
        <kbd
          className="binding-chord"
          data-none={chord ? undefined : true}
          title={`Default: ${fallback}`}
        >
          {shown}
        </kbd>
      </td>
      <td className="binding-actions">
        <button
          type="button"
          className="push-button push-button-small"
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
            className="form-reset"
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
            className="form-reset"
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
