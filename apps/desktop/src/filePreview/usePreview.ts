import { useSyncExternalStore } from "react";

import { useWorkbench } from "../workspace/context";
import type { PreviewState } from "./previewStore";

/** What the preview pane shows, rendering again when it changes. */
export function usePreview(): PreviewState {
  const { preview } = useWorkbench();
  return useSyncExternalStore(preview.subscribe, preview.getState);
}
