import { useEffect, useState } from "react";

import { canAnswer, type ReadPrompt } from "../attention/permissionPrompt";
import type { Session } from "../lib/ipc";
import { useWorkbench } from "../workspace/context";

/** How often the screen of a session that waits for a permission is read again. */
export const PROMPT_POLL_MS = 500;

/**
 * The permission prompt on the screen of `session`, while the window may
 * answer it (`canAnswer`), read again every `PROMPT_POLL_MS`: Claude Code
 * draws it a moment after its hook reports the wait, and redraws it when
 * the terminal is resized. `null` otherwise. Only the sessions that wait
 * for a permission are read at all.
 */
export function usePermissionPrompt(session: Session | undefined): ReadPrompt | null {
  const workbench = useWorkbench();
  const answerable = session !== undefined && canAnswer(session);
  const id = session?.id;
  const since = session?.agent?.waitingSince;
  // Read at once, so that what first renders already has it; by session,
  // so that a prompt never shows under another session.
  const [read, setRead] = useState<{ id: string; prompt: ReadPrompt | null } | null>(() =>
    answerable && id !== undefined ? { id, prompt: workbench.permissionPrompt(id) } : null,
  );

  useEffect(() => {
    if (!answerable || id === undefined) return;
    const update = () => {
      const next = workbench.permissionPrompt(id);
      setRead((previous) =>
        previous?.id === id &&
        previous.prompt?.signature === next?.signature &&
        previous.prompt?.settled === next?.settled
          ? previous
          : { id, prompt: next },
      );
    };
    update();
    const timer = setInterval(update, PROMPT_POLL_MS);
    return () => {
      clearInterval(timer);
    };
  }, [workbench, id, answerable, since]);

  return answerable && read !== null && read.id === id ? read.prompt : null;
}
