/** One action of the bar: its keys and what it does. */
export interface Action {
  /** The keys, written for the user: `↵`, `⌘↵`, `esc`. */
  keys: string;
  label: string;
  onSelect: () => void;
  disabled?: boolean;
  testId?: string;
  /** Spoken in place of the label, which can be shorter on screen. */
  ariaLabel?: string;
}

/**
 * The bar at the bottom of a floating panel (the command palette, the
 * activity inbox), in the manner of Raycast: each action with its keycap,
 * "↵ Open · ⌘↵ Change Shortcut · esc Close". The keys are the way to them;
 * a click works too, and leaves the keyboard where it is, so the buttons
 * are not in the order of Tab.
 */
export function ActionBar({
  actions,
  label,
  testId = "action-bar",
}: {
  actions: Action[];
  label: string;
  testId?: string;
}) {
  return (
    <div className="action-bar" role="group" aria-label={label} data-testid={testId}>
      {actions.map((action) => (
        <button
          key={action.label}
          type="button"
          tabIndex={-1}
          className="action-bar-item"
          data-testid={action.testId}
          aria-label={action.ariaLabel}
          disabled={action.disabled}
          onMouseDown={(event) => {
            // The field keeps the keyboard.
            event.preventDefault();
          }}
          onClick={action.onSelect}
        >
          <kbd className="keycap">{action.keys}</kbd>
          <span className="action-bar-label">{action.label}</span>
        </button>
      ))}
    </div>
  );
}
