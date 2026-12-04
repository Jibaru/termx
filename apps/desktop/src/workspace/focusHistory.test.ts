import { describe, expect, it } from "vitest";

import { FocusHistory } from "./focusHistory";

const all = () => true;

describe("the focus history", () => {
  it("goes back and forward through the sessions focused", () => {
    const history = new FocusHistory();
    for (const id of ["a", "b", "c"]) history.visit(id);

    expect(history.back(all)).toBe("b");
    expect(history.back(all)).toBe("a");
    // Nothing before the first.
    expect(history.back(all)).toBeNull();
    expect(history.current()).toBe("a");
    expect(history.forward(all)).toBe("b");
    expect(history.forward(all)).toBe("c");
    expect(history.forward(all)).toBeNull();
  });

  it("adds nothing when the focus follows a move, or stays on the same session", () => {
    const history = new FocusHistory();
    for (const id of ["a", "b", "b", "c"]) history.visit(id);
    expect(history.list()).toEqual(["a", "b", "c"]);

    // Going back focuses "b": the window reports it, and nothing changes.
    expect(history.back(all)).toBe("b");
    history.visit("b");
    expect(history.list()).toEqual(["a", "b", "c"]);
    expect(history.forward(all)).toBe("c");
  });

  it("drops what was ahead when another session is focused after going back", () => {
    const history = new FocusHistory();
    for (const id of ["a", "b", "c"]) history.visit(id);
    history.back(all);
    history.back(all);
    history.visit("d");

    expect(history.list()).toEqual(["a", "d"]);
    expect(history.forward(all)).toBeNull();
    expect(history.back(all)).toBe("a");
  });

  it("skips the sessions that were closed, and finds them again once reopened", () => {
    const history = new FocusHistory();
    for (const id of ["a", "b", "c", "d"]) history.visit(id);
    const open = new Set(["a", "c", "d"]);
    const exists = (id: string) => open.has(id);

    expect(history.back(exists)).toBe("c");
    expect(history.back(exists)).toBe("a");
    expect(history.forward(exists)).toBe("c");

    open.add("b");
    expect(history.back(exists)).toBe("b");
  });

  it("never stays on the session it is at, when the same one comes up again", () => {
    const history = new FocusHistory();
    for (const id of ["a", "b", "a", "c"]) history.visit(id);
    const exists = (id: string) => id !== "c";
    // From "c", back is "a"; from "a", back skips "b" only if gone.
    expect(history.back(exists)).toBe("a");
    expect(history.back(exists)).toBe("b");
  });

  it("does not move when nothing earlier exists", () => {
    const history = new FocusHistory();
    for (const id of ["a", "b"]) history.visit(id);
    expect(history.back((id) => id === "b")).toBeNull();
    expect(history.current()).toBe("b");
    expect(new FocusHistory().back(all)).toBeNull();
  });

  it("keeps the 50 most recent sessions", () => {
    const history = new FocusHistory();
    for (let n = 0; n < 60; n += 1) history.visit(`s${String(n)}`);
    expect(history.list()).toHaveLength(50);
    expect(history.list()[0]).toBe("s10");
    let steps = 0;
    while (history.back(all) !== null) steps += 1;
    expect(steps).toBe(49);
    expect(history.current()).toBe("s10");
  });
});
