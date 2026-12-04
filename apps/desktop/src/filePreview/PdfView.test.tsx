import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { commandError, content } from "../test/fakePreview";
import { PdfView } from "./PdfView";
import type { PdfDocument } from "./pdf";

const PDF = content("docs/design.pdf", {
  kind: "pdf",
  text: undefined,
  language: undefined,
  mediaType: "application/pdf",
  sizeBytes: 4096,
});

function fakeDocument(pages: number) {
  const drawn: { page: number; scale: number }[] = [];
  const destroy = vi.fn();
  const document: PdfDocument = {
    pages,
    pageSize: () => Promise.resolve({ width: 600, height: 800 }),
    render: (page, _canvas, scale) => {
      drawn.push({ page, scale });
      return Promise.resolve({ width: 600 * scale, height: 800 * scale });
    },
    destroy,
  };
  return { document, drawn, destroy };
}

async function settle(): Promise<void> {
  await act(async () => {
    for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
  });
}

async function show(pages = 5, readPdf = () => Promise.resolve(new ArrayBuffer(8))) {
  const { document, drawn, destroy } = fakeDocument(pages);
  const open = vi.fn(() => Promise.resolve(document));
  const backend = { readPdf: vi.fn(readPdf) };
  const view = render(
    <PdfView
      backend={backend}
      content={PDF}
      token="t:design"
      sessionId="s-1"
      revision={0}
      open={open}
    />,
  );
  await settle();
  return { view, document, drawn, open, backend, destroy };
}

const last = (drawn: { page: number; scale: number }[]) => drawn.at(-1);

describe("a PDF in the preview pane", () => {
  it("reads the document by token, and draws its first page", async () => {
    const { backend, drawn } = await show();
    expect(backend.readPdf).toHaveBeenCalledWith({
      token: "t:design",
      sessionId: "s-1",
      allowOutside: false,
    });
    expect(screen.getByTestId("pdf-pages")).toHaveTextContent("of 5");
    expect(last(drawn)?.page).toBe(1);
  });

  it("goes from page to page with the buttons, the field and the keys", async () => {
    const { drawn } = await show(3);
    fireEvent.click(screen.getByRole("button", { name: "Next page" }));
    await settle();
    expect(last(drawn)?.page).toBe(2);
    expect(screen.getByTestId("pdf-page")).toHaveValue("2");

    fireEvent.click(screen.getByRole("button", { name: "Next page" }));
    await settle();
    expect(screen.getByRole("button", { name: "Next page" })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Previous page" }));
    await settle();
    expect(last(drawn)?.page).toBe(2);

    const field = screen.getByTestId("pdf-page");
    fireEvent.change(field, { target: { value: "99" } });
    fireEvent.keyDown(field, { key: "Enter" });
    await settle();
    // Kept within the document.
    expect(last(drawn)?.page).toBe(3);

    const frame = screen.getByRole("region");
    fireEvent.keyDown(frame, { key: "Home" });
    await settle();
    expect(last(drawn)?.page).toBe(1);
    fireEvent.keyDown(frame, { key: "PageDown" });
    await settle();
    expect(last(drawn)?.page).toBe(2);
  });

  it("zooms in and out, and back to the width of the pane", async () => {
    const { drawn } = await show();
    const fit = last(drawn)?.scale ?? 0;
    fireEvent.click(screen.getByRole("button", { name: "Zoom in" }));
    await settle();
    expect(screen.getByTestId("pdf-zoom")).toHaveTextContent("125%");
    expect(last(drawn)?.scale).toBeCloseTo(fit * 1.25);
    fireEvent.click(screen.getByRole("button", { name: "Zoom out" }));
    fireEvent.click(screen.getByRole("button", { name: "Zoom out" }));
    await settle();
    expect(screen.getByTestId("pdf-zoom")).toHaveTextContent("75%");
    fireEvent.keyDown(screen.getByRole("region"), { key: "0" });
    await settle();
    expect(screen.getByTestId("pdf-zoom")).toHaveTextContent("100%");
    expect(last(drawn)?.scale).toBeCloseTo(fit);
  });

  it("says why it cannot be shown", async () => {
    // eslint-disable-next-line @typescript-eslint/prefer-promise-reject-errors -- a CommandError, as Tauri rejects with
    await show(1, () => Promise.reject(commandError("tooLarge")));
    expect(screen.getByTestId("pdf-error")).toHaveTextContent("This file is too large to preview.");
  });

  it("does not read a document larger than termx draws", async () => {
    const backend = { readPdf: vi.fn(() => Promise.resolve(new ArrayBuffer(8))) };
    render(
      <PdfView
        backend={backend}
        content={{ ...PDF, truncated: true, sizeBytes: 70 * 1024 * 1024 }}
        token="t:huge"
        sessionId="s-1"
        revision={0}
      />,
    );
    await settle();
    expect(backend.readPdf).not.toHaveBeenCalled();
    expect(screen.getByText(/larger than 64 MiB/)).toBeInTheDocument();
  });

  it("releases the document when it is closed", async () => {
    const { view, destroy } = await show();
    view.unmount();
    expect(destroy).toHaveBeenCalled();
  });
});
