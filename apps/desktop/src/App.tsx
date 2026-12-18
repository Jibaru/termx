import {
  type CSSProperties,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";

import {
  ConfigBanner,
  McpConfirmBanner,
  Hint,
  LiveRegion,
  Notices,
  PersistenceBanner,
  RestoreBanner,
} from "./components/Banners";
import {
  ClaudeConsentBanner,
  ClaudeRemoveDialog,
  ClaudeSetupDialog,
} from "./components/ClaudeIntegration";
import {
  ConfirmCloseDialog,
  ConfirmQuitDialog,
  ConfirmRestartDialog,
} from "./components/ConfirmCloseDialog";
import { ActivityInbox } from "./components/ActivityInbox";
import { CommandPalette } from "./components/CommandPalette";
import { EdgeResizer } from "./components/EdgeResizer";
import { HoverCard } from "./filePreview/HoverCard";
import { PreviewPane } from "./filePreview/PreviewPane";
import { usePreview } from "./filePreview/usePreview";
import { PlusIcon, SidebarIcon } from "./icons/glyphs";
import { LayoutView } from "./components/LayoutView";
import { NewSessionDialog } from "./components/NewSessionDialog";
import { SettingsDialog } from "./components/Settings";
import { Sidebar } from "./components/Sidebar";
import { UpdateBanner } from "./components/UpdateBanner";
import { SendRequests } from "./components/SendRequests";
import { SidebarResizer } from "./components/SidebarResizer";
import { SortSwitchedToast, UndoToast } from "./components/UndoToast";
import { Toolbar } from "./components/Toolbar";
import { useTitleBarRegion } from "./components/useTitleBarRegion";
import {
  type Binding,
  COMMAND_LABELS,
  menuShortcuts,
  type CommandId,
  resolveBindings,
  shortcutOf,
} from "./keybindings/keybindings";
import { isInTerminal, isInTextField, useKeybindings } from "./keybindings/useKeybindings";
import { reportError } from "./lib/errorReporting";
import { detectPlatform, type Platform } from "./lib/platform";
import { SIDEBAR_DEFAULT_WIDTH } from "./lib/sidebarWidth";
import { bindingsOf, sidebarOf } from "./config/apply";
import { useAppliedConfig } from "./config/useAppliedConfig";
import { isNumber, readPref, writePref } from "./lib/prefs";
import {
  clampPreviewWidth,
  PREVIEW_DEFAULT_WIDTH,
  PREVIEW_MAX_WIDTH,
  PREVIEW_MIN_WIDTH,
} from "./lib/previewWidth";
import {
  useConfigView,
  useUi,
  useWorkbenchContext,
  useWorkspaceState,
  WorkbenchContext,
  type WorkbenchContextValue,
  withShortcut,
} from "./workspace/context";
import { defaultWorkbench } from "./workspace/instance";
import { sessionOfPane } from "./workspace/layoutTree";
import type { Workbench } from "./workspace/workbench";

interface AppProps {
  /** What the window acts on. Tests pass their own. */
  workbench?: Workbench;
  platform?: Platform;
  /** The key bindings; those of the configuration when omitted. */
  bindings?: readonly Binding[];
}

/** How long after a key a menu command for the same command is its echo. */
const MENU_ECHO_MS = 400;
const PREVIEW_WIDTH_PREF = "previewWidth";

/**
 * The window: the session sidebar on the left, and the main area split
 * into panes, with the banners that say what the user should know.
 */
export function App({ workbench = defaultWorkbench, platform, bindings }: AppProps) {
  const resolvedPlatform = useMemo(() => platform ?? detectPlatform(), [platform]);
  const config = useSyncExternalStore(workbench.config.subscribe, workbench.config.getView);
  const keybindings = config?.effective.keybindings;
  const resolvedBindings = useMemo(
    () =>
      bindings ??
      (keybindings ? bindingsOf(resolvedPlatform, keybindings) : resolveBindings(resolvedPlatform)),
    [bindings, keybindings, resolvedPlatform],
  );
  useAppliedConfig(workbench, config);
  const context = useMemo<WorkbenchContextValue>(
    () => ({ workbench, platform: resolvedPlatform, bindings: resolvedBindings }),
    [workbench, resolvedPlatform, resolvedBindings],
  );

  return (
    <WorkbenchContext value={context}>
      <Window />
    </WorkbenchContext>
  );
}

function Window() {
  const { workbench, bindings, platform } = useWorkbenchContext();
  const state = useWorkspaceState();
  const ui = useUi();
  const workspace = state.status === "ready" ? state.workspace : null;

  // The sidebar starts as `config.toml` says, and follows a change of the
  // file; Cmd+B shows or hides it until termx quits.
  const config = useConfigView();
  const fromConfig = config ? sidebarOf(config.effective.config) : null;
  const configVisible = fromConfig?.visible ?? null;
  const configWidth = fromConfig?.width ?? null;
  const [sidebarVisible, setSidebarVisible] = useState(true);
  const [sidebarWidth, setSidebarWidth] = useState(SIDEBAR_DEFAULT_WIDTH);
  const seen = useRef<{ visible: boolean | null; width: number | null }>({
    visible: null,
    width: null,
  });
  useEffect(() => {
    if (configVisible !== null && configVisible !== seen.current.visible) {
      seen.current.visible = configVisible;
      setSidebarVisible(configVisible);
    }
    if (configWidth !== null && configWidth !== seen.current.width) {
      seen.current.width = configWidth;
      setSidebarWidth(configWidth);
    }
  }, [configVisible, configWidth]);
  const preview = usePreview();
  const titleBar = useTitleBarRegion();
  const [previewWidth, setPreviewWidth] = useState(() =>
    clampPreviewWidth(readPref(PREVIEW_WIDTH_PREF, PREVIEW_DEFAULT_WIDTH, isNumber)),
  );

  useEffect(() => {
    void workbench.bootstrap();
  }, [workbench]);

  // The terminals follow the workspace: those of closed sessions go, and
  // the end-to-end hook and the size of new terminals follow the focus.
  useEffect(() => {
    if (!workspace) return;
    workbench.terminals.retain(new Set(workspace.sessions.map((session) => session.id)));
    workbench.terminals.setActive(sessionOfPane(workspace.layout, workspace.layout.focused));
  }, [workspace, workbench]);

  // Branches may have changed while the window was in the background.
  useEffect(() => {
    const onFocus = () => {
      workbench.refreshGit();
    };
    window.addEventListener("focus", onFocus);
    return () => {
      window.removeEventListener("focus", onFocus);
    };
  }, [workbench]);

  const showSidebar = useCallback((visible: boolean) => {
    setSidebarVisible(visible);
  }, []);

  const focusSidebar = useCallback(() => {
    showSidebar(true);
    // Once the sidebar is on screen.
    requestAnimationFrame(() => {
      document.querySelector<HTMLElement>('.session-tree [tabindex="0"]')?.focus();
    });
  }, [showSidebar]);

  /** Gives the keyboard to the preview pane, or to `selector` in it, once on screen. */
  const focusPreview = useCallback((selector?: string) => {
    let tries = 0;
    const attempt = () => {
      const pane = document.querySelector<HTMLElement>(".preview-pane");
      const target = selector ? pane?.querySelector<HTMLElement>(selector) : pane;
      if (target) target.focus();
      // The changes are read first: their list comes a moment later.
      else if (tries++ < 20) setTimeout(attempt, 50);
      else pane?.focus();
    };
    requestAnimationFrame(attempt);
  }, []);

  const run = useCallback(
    (command: CommandId, target: EventTarget | null) => {
      switch (command) {
        case "newSession":
          workbench.openNewSessionDialog();
          return;
        case "newSiblingSession":
          void workbench.createSibling();
          return;
        case "closeSession":
          void workbench.requestClose();
          return;
        case "reopenClosedSession":
          void workbench.reopenClosed();
          return;
        case "splitRight":
          void workbench.split("row");
          return;
        case "splitDown":
          void workbench.split("column");
          return;
        case "closePane":
          void workbench.closePane();
          return;
        case "focusPaneLeft":
          void workbench.focusDirection("left");
          return;
        case "focusPaneRight":
          void workbench.focusDirection("right");
          return;
        case "focusPaneUp":
          void workbench.focusDirection("up");
          return;
        case "focusPaneDown":
          void workbench.focusDirection("down");
          return;
        case "nextSession":
          void workbench.cycle(1);
          return;
        case "previousSession":
          void workbench.cycle(-1);
          return;
        case "focusBack":
          void workbench.goBack();
          return;
        case "focusForward":
          void workbench.goForward();
          return;
        case "openCommandPalette":
          workbench.openPalette();
          return;
        case "clearScrollback":
          workbench.clearScrollback();
          return;
        case "toggleSidebar":
          showSidebar(!sidebarVisible);
          return;
        case "focusSidebar":
          focusSidebar();
          return;
        case "jumpToWaitingSession":
          void workbench.jumpToWaiting();
          return;
        case "nextWaitingSession":
          void workbench.nextWaiting();
          return;
        case "cycleActivityFilter":
          showSidebar(true);
          workbench.cycleActivityFilter();
          return;
        case "toggleSidebarSort":
          showSidebar(true);
          void workbench.toggleSidebarSort();
          return;
        case "openActivity":
          workbench.openActivity();
          return;
        case "openSettings":
          workbench.openSettings();
          return;
        case "togglePreview": {
          const showing = !workbench.preview.getState().visible;
          workbench.togglePreview();
          if (showing) focusPreview();
          else workbench.returnFocus();
          return;
        }
        case "openChanges":
          workbench.openChanges();
          focusPreview(".change-item");
          return;
        case "previewLastPath":
          void workbench.previewLastPath();
          return;
        case "findInPreview":
          workbench.preview.requestFind();
          return;
        case "renameSession": {
          const row =
            target instanceof Element
              ? target.closest<HTMLElement>("[data-session-id]")?.dataset.sessionId
              : undefined;
          const id = row ?? workbench.focusedSession()?.id;
          if (id === undefined) return;
          showSidebar(true);
          workbench.startRenaming(id);
          return;
        }
        default: {
          const n = Number(/^jumpToSession(\d)$/.exec(command)?.[1]);
          if (n > 0) void workbench.jumpTo(n);
        }
      }
    },
    [workbench, showSidebar, sidebarVisible, focusSidebar, focusPreview],
  );

  // The selection of the sidebar turns grey while another window has the focus.
  const subscribeFocus = useCallback(
    (listener: () => void) => workbench.focus.subscribe(listener),
    [workbench],
  );
  const windowFocused = useSyncExternalStore(subscribeFocus, () => workbench.focus.focused());

  const runFromPalette = useCallback(
    (command: CommandId) => {
      run(command, null);
    },
    [run],
  );

  // A menu command that repeats a key just handled is the same press seen
  // twice (the menu bar and the page both saw it): it runs once.
  const lastKey = useRef<{ command: CommandId; at: number } | null>(null);
  const runFromKey = useCallback(
    (command: CommandId, target: EventTarget | null) => {
      lastKey.current = { command, at: Date.now() };
      run(command, target);
    },
    [run],
  );
  useKeybindings(bindings, runFromKey, ui.dialog.kind === "none");

  // The menu bar of macOS shows, and binds, the keys of these bindings.
  useEffect(() => {
    if (platform !== "macos") return;
    workbench.workspace.backend
      .setMenuShortcuts(menuShortcuts(bindings))
      .catch((error: unknown) => {
        reportError("menu-shortcuts", error);
      });
  }, [bindings, platform, workbench]);

  // The menu bar of macOS, and the confirmation before quitting.
  const latestRun = useRef({ run, enabled: ui.dialog.kind === "none" });
  useEffect(() => {
    latestRun.current = { run, enabled: ui.dialog.kind === "none" };
  });
  useEffect(() => {
    const backend = workbench.workspace.backend;
    const stops = [
      backend.onMenuCommand((command) => {
        if (!latestRun.current.enabled || !(command in COMMAND_LABELS)) return;
        const focus = document.activeElement;
        // Typing in a field keeps every key, the menu's included.
        if (!isInTerminal(focus) && isInTextField(focus)) return;
        const key = lastKey.current;
        if (key?.command === command && Date.now() - key.at < MENU_ECHO_MS) return;
        latestRun.current.run(command as CommandId, focus);
      }),
      backend.onQuitRequested(workbench.requestQuit),
      // A click on a notification brings its session to the front.
      workbench.claude.backend.onNotificationClicked(workbench.openFromNotification),
    ];
    return () => {
      for (const stop of stops) {
        stop.then((unlisten) => {
          unlisten();
        }, ignoreFailure);
      }
    };
  }, [workbench]);

  const shellStyle = {
    "--sidebar-width": `${String(sidebarWidth)}px`,
    "--preview-width": `${String(previewWidth)}px`,
  } as CSSProperties;
  const toggleLabel = withShortcut(
    "Show the sidebar",
    shortcutOf(bindings, "toggleSidebar", platform),
  );
  const newLabel = withShortcut("New session", shortcutOf(bindings, "newSession", platform));

  return (
    <div
      className="app-shell"
      data-sidebar={sidebarVisible ? "visible" : "hidden"}
      data-preview={preview.visible ? "visible" : "hidden"}
      data-window-focused={windowFocused}
      style={shellStyle}
    >
      {sidebarVisible ? (
        <>
          <Sidebar
            onHide={() => {
              showSidebar(false);
            }}
          />
          <SidebarResizer
            width={sidebarWidth}
            onResize={setSidebarWidth}
            onCommit={(width) => {
              setSidebarWidth(width);
              workbench.saveSidebarWidth(width);
            }}
          />
        </>
      ) : (
        <nav className="sidebar-rail" aria-label="Sidebar" {...titleBar}>
          <button
            type="button"
            className="icon-button"
            data-testid="show-sidebar"
            aria-label={toggleLabel}
            title={toggleLabel}
            onClick={() => {
              showSidebar(true);
            }}
          >
            <SidebarIcon />
          </button>
          <button
            type="button"
            className="icon-button"
            aria-label={newLabel}
            title={newLabel}
            onClick={workbench.openNewSessionDialog}
          >
            <PlusIcon />
          </button>
        </nav>
      )}
      <main className="main-area" aria-label="Terminals">
        <Toolbar run={runFromPalette} />
        <UpdateBanner />
        <ConfigBanner />
        <McpConfirmBanner />
        <PersistenceBanner />
        <ClaudeConsentBanner />
        <RestoreBanner />
        <div className="layout-root">
          {workspace && <LayoutView node={workspace.layout.root} workspace={workspace} />}
          {state.status === "failed" && (
            <p className="layout-error" role="alert">
              termx could not load its sessions: {state.message}
            </p>
          )}
        </div>
        <Notices />
        <UndoToast />
        <SortSwitchedToast />
        <SendRequests />
        <Hint />
      </main>
      {preview.visible && (
        <>
          <EdgeResizer
            width={previewWidth}
            min={PREVIEW_MIN_WIDTH}
            max={PREVIEW_MAX_WIDTH}
            side="right"
            label="Resize the preview"
            className="preview-resizer"
            testId="preview-resizer"
            onResize={setPreviewWidth}
            onCommit={(width) => {
              setPreviewWidth(width);
              writePref(PREVIEW_WIDTH_PREF, width);
            }}
          />
          <PreviewPane />
        </>
      )}
      <LiveRegion />
      <HoverCard />
      {ui.dialog.kind === "newSession" && <NewSessionDialog />}
      {ui.dialog.kind === "confirmClose" && <ConfirmCloseDialog session={ui.dialog.session} />}
      {ui.dialog.kind === "confirmRestart" && <ConfirmRestartDialog session={ui.dialog.session} />}
      {ui.dialog.kind === "claudeSetup" && <ClaudeSetupDialog />}
      {ui.dialog.kind === "claudeRemove" && <ClaudeRemoveDialog />}
      {ui.dialog.kind === "settings" && <SettingsDialog />}
      {ui.dialog.kind === "activity" && <ActivityInbox />}
      {ui.dialog.kind === "palette" && <CommandPalette run={runFromPalette} />}
      {ui.dialog.kind === "confirmQuit" && (
        // A repeated close or quit shows it afresh, with the focus on Quit.
        <ConfirmQuitDialog key={ui.dialog.asked} running={ui.dialog.running} />
      )}
    </div>
  );
}

/** Listening to an event failed: it was logged where it failed. */
function ignoreFailure(): void {
  // Nothing to undo.
}
