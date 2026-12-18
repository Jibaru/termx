import { describe, expect, it, vi } from "vitest";

import type { WorkspaceSnapshot } from "../lib/ipc";
import { session, workspace } from "../test/workspaceFixtures";
import { buildSidebar } from "./grouping";
import { SidebarOrder } from "./sidebarOrder";

function setup(initial: WorkspaceSnapshot) {
  let current = initial;
  const order = new SidebarOrder(() => current);
  const shown = () => buildSidebar(order.arrange(current)).order;
  const use = (id: string, at: number) => {
    current = {
      ...current,
      sessions: current.sessions.map((each) =>
        each.id === id ? { ...each, lastUsedAt: at } : each,
      ),
    };
  };
  return { order, shown, use };
}

const three = () =>
  workspace([
    session("s-1", { lastUsedAt: 1 }),
    session("s-2", { lastUsedAt: 3 }),
    session("s-3", { lastUsedAt: 2 }),
  ]);

describe("the order the sidebar shows", () => {
  it("is the order of the user in manual, whatever was used", () => {
    const { order, shown, use } = setup(three());
    use("s-3", 10);
    expect(order.getMode()).toBe("manual");
    expect(shown()).toEqual(["s-1", "s-2", "s-3"]);
  });

  it("follows recent use at once when nothing holds it", () => {
    const { order, shown, use } = setup(three());
    order.setMode("recent");
    expect(shown()).toEqual(["s-2", "s-3", "s-1"]);
    use("s-1", 10);
    expect(shown()).toEqual(["s-1", "s-2", "s-3"]);
  });

  it("is held still until every reason to hold it is gone, then says so once", () => {
    const { order, shown, use } = setup(three());
    order.setMode("recent");
    const listener = vi.fn();
    order.subscribe(listener);

    order.hold("pointer");
    order.hold("keyboard");
    use("s-1", 10);
    expect(shown()).toEqual(["s-2", "s-3", "s-1"]);
    order.release("pointer");
    expect(shown()).toEqual(["s-2", "s-3", "s-1"]);
    expect(listener).not.toHaveBeenCalled();
    order.release("keyboard");
    expect(shown()).toEqual(["s-1", "s-2", "s-3"]);
    expect(listener).toHaveBeenCalledTimes(1);
  });

  it("shows the new sort at once when the user switches to it, even while held", () => {
    const { order, shown } = setup(three());
    order.hold("pointer");
    order.setMode("recent");
    expect(shown()).toEqual(["s-2", "s-3", "s-1"]);
    order.setMode("manual");
    expect(shown()).toEqual(["s-1", "s-2", "s-3"]);
  });

  it("gives the same object for the same workspace", () => {
    const snapshot = three();
    const order = new SidebarOrder(() => snapshot);
    order.setMode("recent");
    expect(order.arrange(snapshot)).toBe(order.arrange(snapshot));
  });
});
