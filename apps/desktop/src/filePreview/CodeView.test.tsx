import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import {
  centredTop,
  displayWidth,
  FALLBACK_VIEWPORT,
  lineAt,
  lineOffsets,
  OVERSCAN,
  ROW_HEIGHT,
  visibleRange,
} from "./codeText";
import { CodeView } from "./CodeView";

/** About 2 MiB of code: 50,000 lines of 52 characters, every 1,000th with a marker. */
function bigFile(): string {
  const lines: string[] = [];
  for (let index = 1; index <= 50_000; index++) {
    const marker = index % 1_000 === 0 ? "NEEDLE" : "      ";
    lines.push(`const value${String(index).padStart(5, "0")} = compute(${marker}); // ok`);
  }
  return lines.join("\n");
}

function view(props: Partial<Parameters<typeof CodeView>[0]> & { text: string }) {
  return render(<CodeView revision={0} wrap={false} findRequest={0} label="Contents" {...props} />);
}

function rendered(): number[] {
  return [...screen.getByTestId("code-view").querySelectorAll("[data-line]")].map((row) =>
    Number(row.getAttribute("data-line")),
  );
}

const MAX_ROWS = Math.ceil(FALLBACK_VIEWPORT / ROW_HEIGHT) + 2 * OVERSCAN + 2;

describe("a large file in the code view", () => {
  const text = bigFile();

  it("renders only the rows in view, and keeps the full height to scroll", () => {
    expect(text.length).toBeGreaterThan(2 * 1024 * 1024);
    const started = performance.now();
    view({ text });
    const ms = performance.now() - started;

    expect(rendered().length).toBeLessThanOrEqual(MAX_ROWS);
    expect(rendered()[0]).toBe(1);
    const spacers = screen
      .getByTestId("code-view")
      .querySelectorAll<HTMLElement>("div[aria-hidden]");
    const below = Number.parseFloat(spacers[spacers.length - 1]?.style.height ?? "0");
    expect(below).toBe((50_000 - rendered().length) * ROW_HEIGHT);
    console.info(`code view, 2 MiB: first render ${ms.toFixed(1)} ms`);
  });

  it("follows the scroll of the user", () => {
    view({ text });
    const region = screen.getByTestId("code-view");

    act(() => {
      region.scrollTop = 20_000 * ROW_HEIGHT;
      fireEvent.scroll(region);
    });

    expect(rendered()).toContain(20_001);
    expect(rendered()).not.toContain(1);
    expect(rendered().length).toBeLessThanOrEqual(MAX_ROWS);
  });

  it("scrolls to a line far down and marks it", () => {
    view({ text, line: 30_000 });
    const region = screen.getByTestId("code-view");

    expect(region.scrollTop).toBe(29_999.5 * ROW_HEIGHT - FALLBACK_VIEWPORT / 2);
    expect(region.querySelector('[data-line="30000"]')).toHaveAttribute("data-target");
  });

  it("searches it in well under a frame per key, and goes from match to match", () => {
    const { rerender } = view({ text });
    rerender(<CodeView text={text} revision={0} wrap={false} findRequest={1} label="Contents" />);
    const input = screen.getByTestId("find-input");

    const timings: number[] = [];
    for (const query of ["N", "NE", "NEE", "NEED", "NEEDL", "NEEDLE"]) {
      const started = performance.now();
      act(() => {
        fireEvent.change(input, { target: { value: query } });
      });
      timings.push(performance.now() - started);
    }
    expect(screen.getByTestId("find-count")).toHaveTextContent("1 of 50");
    const worst = Math.max(...timings.slice(1));
    console.info(
      `code view, 2 MiB: find per key ${timings.map((each) => each.toFixed(1)).join(", ")} ms`,
    );
    // The target is 50 ms; the budget is loose for slow CI machines.
    expect(worst).toBeLessThan(150);

    // The first match is off screen: the view goes to it.
    const region = screen.getByTestId("code-view");
    expect(region.querySelector("mark[data-active]")?.closest("[data-line]")).toHaveAttribute(
      "data-line",
      "1000",
    );
    act(() => {
      fireEvent.keyDown(input, { key: "Enter" });
    });
    expect(region.querySelector("mark[data-active]")?.closest("[data-line]")).toHaveAttribute(
      "data-line",
      "2000",
    );
    expect(region.scrollTop).toBe(
      centredTop(lineOffsets(text.split("\n"), null), 1_999, FALLBACK_VIEWPORT),
    );
    act(() => {
      fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
      fireEvent.keyDown(input, { key: "Enter", shiftKey: true });
    });
    expect(screen.getByTestId("find-count")).toHaveTextContent("50 of 50");
    expect(region.querySelector('[data-line="50000"] mark[data-active]')).not.toBeNull();
    expect(rendered().length).toBeLessThanOrEqual(MAX_ROWS);
  });
});

describe("the rows of the code view", () => {
  it("are one per line without wrapping, and as many as a line needs with it", () => {
    const lines = ["short", "x".repeat(25), "", "\tab"];
    expect([...lineOffsets(lines, null)]).toEqual([0, 18, 36, 54, 72]);
    expect([...lineOffsets(lines, 10)]).toEqual([0, 18, 72, 90, 108]);
    expect(displayWidth("\tab")).toBe(10);
  });

  it("find the line at a height, and the range to render", () => {
    const offsets = lineOffsets(
      Array.from({ length: 1_000 }, () => "x"),
      null,
    );
    expect(lineAt(offsets, 0)).toBe(0);
    expect(lineAt(offsets, 18 * 500 + 3)).toBe(500);
    expect(visibleRange(offsets, 18 * 500, 180, 5)).toEqual({ first: 495, last: 515 });
    expect(visibleRange(lineOffsets([], null), 0, 180)).toEqual({ first: 0, last: -1 });
  });

  it("wrap long lines in the view", () => {
    view({ text: `${"word ".repeat(400)}\nsecond`, wrap: true });

    expect(screen.getByTestId("code-view")).toHaveAttribute("data-wrap");
    expect(rendered()).toEqual([1, 2]);
  });
});
