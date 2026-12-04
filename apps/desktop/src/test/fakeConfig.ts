import contract from "../lib/ipc.contract.json";
import type { ConfigBackend } from "../config/backend";
import { COMMAND_LABELS, type CommandId, defaultBindings } from "../keybindings/keybindings";
import type { Platform } from "../lib/platform";
import type {
  Config,
  ConfigChange,
  ConfigChangeOp,
  ConfigDiagnostic,
  ConfigView,
  ImportedPrefs,
  ThemeListing,
} from "../lib/ipc";

/**
 * The configuration on the Rust side, as far as the window can tell: the
 * defaults of the contract (those of macOS), changed by `setConfig` as the
 * Rust side would, and by a test that plays an edit of the file (`edit`).
 * `refuse` makes the next changes come back refused with a problem.
 */

/**
 * The configuration without a file, from the contract (which is that of
 * macOS), with the key bindings of `platform`.
 */
export function defaultView(platform: Platform = "linux"): ConfigView {
  const view = structuredClone(contract.config) as unknown as ConfigView;
  const keybindings: ConfigView["effective"]["keybindings"] = {};
  for (const command of Object.keys(COMMAND_LABELS) as CommandId[]) keybindings[command] = null;
  for (const binding of defaultBindings(platform)) keybindings[binding.command] = binding.chord;
  return {
    ...view,
    effective: { ...view.effective, keybindings },
    errors: [],
    warnings: [],
    setKeys: [],
    fileExists: false,
    generation: 1,
  };
}

function setKey(config: Config, key: string, value: unknown): void {
  const parts = key.split(".");
  let node = config as unknown as Record<string, unknown>;
  for (const part of parts.slice(0, -1)) {
    node = node[part] as Record<string, unknown>;
  }
  const last = parts.at(-1) ?? key;
  if (value === undefined) Reflect.deleteProperty(node, last);
  else node[last] = value;
}

export function fakeConfig(initial: ConfigView = defaultView()) {
  let view = initial;
  let listener: ((view: ConfigView) => void) | null = null;
  const calls: { command: string; args: unknown[] }[] = [];
  let refusal: ConfigDiagnostic | null = null;
  const defaults = defaultView().effective.config;

  const apply = (changes: ConfigChangeOp[]): ConfigView => {
    const next = structuredClone(view);
    for (const change of changes) {
      const value =
        change.op === "set"
          ? change.value
          : change.key.startsWith("keybindings.")
            ? undefined
            : change.key
                .split(".")
                .reduce<unknown>((node, part) => (node as Record<string, unknown>)[part], defaults);
      setKey(next.effective.config, change.key, value);
      next.setKeys = next.setKeys.filter((key) => key !== change.key);
      if (change.op === "set") next.setKeys.push(change.key);
    }
    next.fileExists = true;
    next.generation = view.generation + 1;
    return next;
  };

  const backend: ConfigBackend = {
    getConfig: () => {
      calls.push({ command: "getConfig", args: [] });
      return Promise.resolve(view);
    },
    setConfig: (changes) => {
      calls.push({ command: "setConfig", args: [changes] });
      if (refusal) {
        const change: ConfigChange = { applied: false, problems: [refusal], config: view };
        return Promise.resolve(change);
      }
      view = apply(changes);
      return Promise.resolve({ applied: true, problems: [], config: view });
    },
    importConfigPrefs: (prefs: ImportedPrefs) => {
      calls.push({ command: "importConfigPrefs", args: [prefs] });
      if (refusal) {
        // As the Rust side answers when the file cannot take them.
        // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors
        return Promise.reject({
          command: "config_import_prefs",
          kind: "invalidSettings",
          message: refusal.message,
        });
      }
      const changes: ConfigChangeOp[] = [];
      if (prefs.sidebarWidth != null)
        changes.push({ op: "set", key: "sidebar.width", value: prefs.sidebarWidth });
      if (prefs.sidebarVisible != null)
        changes.push({ op: "set", key: "sidebar.visible", value: prefs.sidebarVisible });
      if (prefs.notifyWhenWaiting != null)
        changes.push({ op: "set", key: "alerts.waiting_notify", value: prefs.notifyWhenWaiting });
      if (prefs.notifyWhenDone != null) {
        changes.push({ op: "set", key: "alerts.done_notify", value: prefs.notifyWhenDone });
        changes.push({ op: "set", key: "alerts.error_notify", value: prefs.notifyWhenDone });
      }
      if (changes.length > 0) view = apply(changes);
      return Promise.resolve(view);
    },
    openConfigFile: () => {
      calls.push({ command: "openConfigFile", args: [] });
      return Promise.resolve();
    },
    revealThemesFolder: () => {
      calls.push({ command: "revealThemesFolder", args: [] });
      return Promise.resolve();
    },
    listThemes: () => {
      calls.push({ command: "listThemes", args: [] });
      return Promise.resolve(structuredClone(contract.themeListings) as unknown as ThemeListing[]);
    },
    onConfigChanged: (handler) => {
      listener = handler;
      return Promise.resolve(() => {
        listener = null;
      });
    },
  };

  /** The file changed on disk: the Rust side sends the new configuration. */
  const edit = (change: (view: ConfigView) => ConfigView) => {
    view = { ...change(structuredClone(view)), generation: view.generation + 1 };
    listener?.(view);
  };

  const callsOf = (command: keyof ConfigBackend) =>
    calls.filter((call) => call.command === command).map((call) => call.args);

  return {
    backend,
    callsOf,
    edit,
    get view() {
      return view;
    },
    refuse(problem: ConfigDiagnostic | null) {
      refusal = problem;
    },
  };
}
