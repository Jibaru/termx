import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import glyphStyles from "../styles/glyphs.css?raw";
import type { SessionKind } from "../lib/ipc";
import type { GitChangeStatus } from "../lib/ipc";
import { ChangeIcon } from "./ChangeIcon";
import { GLYPH_STROKE } from "./Glyph";
import { CHANGE_TEXT } from "./changeText";
import * as glyphs from "./glyphs";
import { KindIcon } from "./KindIcon";
import { StatusIcon } from "./StatusIcon";
import { type IconStatus, STATUS_TEXT } from "./statusText";

const STATUSES = Object.keys(STATUS_TEXT) as IconStatus[];
const KINDS: SessionKind[] = ["claude", "shell", "background"];

function shapeOf(element: Element): string {
  return element.getAttribute("data-shape") ?? "";
}

describe("the status icons", () => {
  it("give every state a shape of its own and a name", () => {
    render(
      <div>
        {STATUSES.map((status) => (
          <StatusIcon key={status} status={status} />
        ))}
      </div>,
    );

    const icons = screen.getAllByRole("img");
    expect(icons).toHaveLength(STATUSES.length);
    const shapes = icons.map(shapeOf);
    expect(new Set(shapes).size).toBe(STATUSES.length);
    for (const status of STATUSES) {
      const icon = screen.getByRole("img", { name: STATUS_TEXT[status].label });
      expect(shapeOf(icon)).toBe(`status-${status}`);
      // The tooltip explains the state.
      expect(icon.querySelector("title")?.textContent).toBe(STATUS_TEXT[status].description);
    }
  });

  it("draw the same shape at every size, in the colour of the state", () => {
    const { container } = render(
      <div>
        <StatusIcon status="failed" size={12} />
        <StatusIcon status="failed" size={20} />
      </div>,
    );
    const [small, large] = [...container.querySelectorAll("svg")];
    // Each icon has a mask of its own, under an id of its own.
    const drawing = (svg: Element | undefined) =>
      svg?.innerHTML.replace(/<title>.*<\/title>/, "").replace(/glyph-[\w-]+/g, "glyph-id");

    expect(small?.getAttribute("width")).toBe("12");
    expect(large?.getAttribute("width")).toBe("20");
    expect(drawing(small)).toBe(drawing(large));
    expect(small?.getAttribute("data-tone")).toBe("danger");
  });

  it("make the states that wait for the user the loudest, and the only ones in that colour", () => {
    const loud = STATUSES.filter((status) => STATUS_TEXT[status].tone === "attention");
    expect(loud.sort()).toEqual(["waitingForAuth", "waitingForInput", "waitingForPermission"]);
    // A program that failed is red, like a failed session, but not loud.
    expect(STATUS_TEXT.error.tone).toBe("danger");
  });

  it("turn work with a progress into a ring that fills", () => {
    const { container } = render(
      <div>
        <StatusIcon status="working" progress={40} />
        <StatusIcon status="working" progress={0} />
        <StatusIcon status="working" progress={250} />
        <StatusIcon status="working" progress={null} />
        <StatusIcon status="waitingForPermission" progress={40} />
      </div>,
    );
    const [forty, zero, over, none, blocked] = [...container.querySelectorAll("svg")];
    expect(forty && shapeOf(forty)).toBe("status-working-progress");
    expect(forty?.querySelector(".icon-progress")?.getAttribute("stroke-dasharray")).toBe("40 100");
    // Nothing done yet: the faint ring alone.
    expect(zero?.querySelector(".icon-progress")).toBeNull();
    expect(over?.querySelector(".icon-progress")?.getAttribute("stroke-dasharray")).toBe("100 100");
    expect(none && shapeOf(none)).toBe("status-working");
    // A wait keeps its shape: it must stay recognisable.
    expect(blocked && shapeOf(blocked)).toBe("status-waitingForPermission");
  });

  it("can say something more specific, or step aside for the words next to them", () => {
    render(
      <div>
        <StatusIcon status="failed" title="Claude Code is not installed." />
        <StatusIcon status="running" decorative />
      </div>,
    );

    expect(screen.getByRole("img", { name: "Failed" }).querySelector("title")).toHaveTextContent(
      "Claude Code is not installed.",
    );
    expect(screen.getAllByRole("img")).toHaveLength(1);
  });

  it("knock the mark out of a filled glyph, under a mask of its own", () => {
    const { container } = render(
      <div>
        <StatusIcon status="waitingForPermission" />
        <StatusIcon status="waitingForPermission" />
        <StatusIcon status="done" />
        <StatusIcon status="error" />
        <StatusIcon status="waitingForAuth" />
      </div>,
    );
    const masks = [...container.querySelectorAll("mask")].map((mask) => mask.id);
    expect(masks).toHaveLength(5);
    expect(new Set(masks).size).toBe(5);
    for (const id of masks) {
      expect(container.querySelector(`[mask="url(#${id})"]`)).not.toBeNull();
    }
  });

  it("draw a done the user has seen as a grey check, an error as it was", () => {
    render(
      <div>
        <StatusIcon status="done" seen />
        <StatusIcon status="error" seen />
      </div>,
    );
    const [done, error] = screen.getAllByRole("img");
    expect(done && shapeOf(done)).toBe("status-done-seen");
    expect(done).toHaveAttribute("data-tone", "muted");
    expect(done).toHaveAccessibleName("Done");
    expect(error && shapeOf(error)).toBe("status-error");
    expect(error).toHaveAttribute("data-tone", "danger");
  });

  it("show work in the accent, and an error in red, as the redesign asks", () => {
    expect(STATUS_TEXT.working.tone).toBe("accent");
    expect(STATUS_TEXT.done.tone).toBe("accent");
    expect(STATUS_TEXT.failed.tone).toBe("danger");
    expect(STATUS_TEXT.exitedError.tone).toBe("danger");
  });

  it("turn while working, and not at all for people who ask for less motion", () => {
    const { container } = render(<StatusIcon status="working" />);
    expect(container.querySelector(".glyph-spin")).not.toBeNull();
    expect(glyphStyles).toMatch(/@media \(prefers-reduced-motion: reduce\) \{\s*\.glyph-spin/);
  });
});

describe("the kind icons", () => {
  it("give every kind a shape of its own and a name", () => {
    render(
      <div>
        {KINDS.map((kind) => (
          <KindIcon key={kind} kind={kind} decorative={false} />
        ))}
      </div>,
    );

    const icons = screen.getAllByRole("img");
    expect(new Set(icons.map(shapeOf)).size).toBe(KINDS.length);
    for (const name of ["Claude Code", "Shell", "Background command"]) {
      expect(screen.getByRole("img", { name })).toBeInTheDocument();
    }
  });

  it("are all neutral grey, and none of them is a brand mark", () => {
    const { container } = render(
      <div>
        {KINDS.map((kind) => (
          <KindIcon key={kind} kind={kind} />
        ))}
      </div>,
    );
    const svgs = [...container.querySelectorAll("svg")];
    expect(svgs.map((svg) => svg.getAttribute("data-tone"))).toEqual(["muted", "muted", "muted"]);
    // The agent glyph is a window with a prompt and a sparkle: no eight-pointed
    // spark, and not the speech bubble of "waiting for input".
    expect(container.querySelector(".kind-claude circle")).toBeNull();
    const claude = container.querySelector(".kind-claude")?.innerHTML ?? "";
    const { container: input } = render(<StatusIcon status="waitingForInput" />);
    const bubble = input.querySelector("path")?.getAttribute("d") ?? "";
    expect(claude).not.toContain(bubble);
    expect(container.querySelector(".kind-claude rect")).not.toBeNull();
  });

  it("draw a kind this version does not know as a shell", () => {
    const { container } = render(<KindIcon kind={"robot" as SessionKind} />);

    expect(shapeOf(container.querySelector("svg") ?? document.body)).toBe("kind-shell");
  });
});

describe("the glyphs of the interface", () => {
  it("each have a shape of their own, and are decorative unless named", () => {
    const icons = Object.entries(glyphs);
    const { container } = render(
      <div>
        {icons.map(([name, Icon]) => (
          <Icon key={name} />
        ))}
      </div>,
    );
    const svgs = [...container.querySelectorAll("svg")];

    expect(new Set(svgs.map(shapeOf)).size).toBe(icons.length);
    expect(svgs.every((svg) => svg.getAttribute("aria-hidden") === "true")).toBe(true);

    // One regular weight for every glyph of the toolbar, footer and menus.
    expect(svgs.every((svg) => svg.getAttribute("stroke-width") === String(GLYPH_STROKE))).toBe(
      true,
    );
    expect(svgs.every((svg) => svg.getAttribute("viewBox") === "0 0 16 16")).toBe(true);

    render(<glyphs.WarningIcon label="Warning" />);
    expect(screen.getByRole("img", { name: "Warning" })).toBeInTheDocument();
  });
});

describe("the icons of changed files", () => {
  const statuses = Object.keys(CHANGE_TEXT) as GitChangeStatus[];

  it("give every status a shape of its own, a name and a colour", () => {
    render(
      <div>
        {statuses.map((status) => (
          <ChangeIcon key={status} status={status} />
        ))}
      </div>,
    );

    const icons = screen.getAllByRole("img");
    expect(new Set(icons.map(shapeOf)).size).toBe(statuses.length);
    for (const status of statuses) {
      const icon = screen.getByRole("img", { name: CHANGE_TEXT[status].label });
      expect(icon.getAttribute("data-tone")).toBe(CHANGE_TEXT[status].tone);
    }
  });

  it.each(["copied", "toString", "constructor", "__proto__"])(
    "draw a status this version does not know (%s) as a neutral square",
    (status) => {
      render(<ChangeIcon status={status as GitChangeStatus} />);

      const icon = screen.getByRole("img", { name: "Changed" });
      expect(shapeOf(icon)).toBe("change-unknown");
      expect(icon.getAttribute("data-tone")).toBe("muted");
    },
  );
});
