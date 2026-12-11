import { describe, expect, it, vi } from "vitest";

import { createGlassFrameReporter, roundFrame, watchGlassFrame } from "./glassFrame";

function manualSchedule() {
  const queue: (() => void)[] = [];
  return {
    schedule: (callback: () => void) => {
      queue.push(callback);
    },
    flush: () => {
      while (queue.length > 0) queue.shift()?.();
    },
  };
}

describe("the frame of the floating sidebar", () => {
  it("is rounded to whole points", () => {
    expect(roundFrame({ x: 8.4, y: 7.6, width: 271.5, height: 784.2 })).toEqual({
      x: 8,
      y: 8,
      width: 272,
      height: 784,
    });
  });

  it("is sent once a frame, and only when it changed", () => {
    const send = vi.fn();
    const { schedule, flush } = manualSchedule();
    const reporter = createGlassFrameReporter(send, schedule);
    const frame = { x: 8, y: 8, width: 272, height: 784 };

    reporter.report(frame);
    reporter.report({ ...frame, height: 700 });
    flush();
    expect(send.mock.calls).toEqual([[{ ...frame, height: 700 }]]);

    reporter.report({ ...frame, height: 700.2 });
    flush();
    expect(send).toHaveBeenCalledTimes(1);

    reporter.report(null);
    flush();
    expect(send).toHaveBeenLastCalledWith(null);
    reporter.report(null);
    flush();
    expect(send).toHaveBeenCalledTimes(2);
  });

  it("is reported while the element is there, and null once it is gone", () => {
    const report = vi.fn();
    const element = document.createElement("aside");
    element.getBoundingClientRect = () => ({ left: 8, top: 8, width: 272, height: 784 }) as DOMRect;
    const stop = watchGlassFrame(element, { report });
    expect(report).toHaveBeenLastCalledWith({ x: 8, y: 8, width: 272, height: 784 });
    window.dispatchEvent(new Event("resize"));
    expect(report).toHaveBeenCalledTimes(2);
    stop();
    expect(report).toHaveBeenLastCalledWith(null);
    window.dispatchEvent(new Event("resize"));
    expect(report).toHaveBeenCalledTimes(3);
  });
});
