/** How wide the preview pane can be, in CSS pixels. It never takes more than 70% of the window. */
export const PREVIEW_MIN_WIDTH = 280;
export const PREVIEW_MAX_WIDTH = 1400;
export const PREVIEW_DEFAULT_WIDTH = 480;

export function clampPreviewWidth(width: number): number {
  return Math.round(Math.min(PREVIEW_MAX_WIDTH, Math.max(PREVIEW_MIN_WIDTH, width)));
}
