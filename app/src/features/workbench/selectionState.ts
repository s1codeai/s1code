import { effect, signal, untracked } from "nsh";
import { currentThreadId } from "../../store/selection";
import { activeWorkbenchPane } from "../../shared/panes";

import type { SelectionRecord } from "./selection";

type Selection = { thread: string; pane: string; read: () => SelectionRecord | null };
const selected = signal<Selection | null>(null);

export function trackSelection(paneId: () => string, read: Selection["read"]) {
  effect(() => {
    const thread = currentThreadId();
    const pane = paneId();
    if (!thread || activeWorkbenchPane()?.id !== pane) return;
    const entry = { thread, pane, read };
    selected.set(entry);
    return () => untracked(() => {
      if (selected() === entry) selected.set(null);
    });
  });
}

export function activeSelection(thread: string, pane: string) {
  const entry = selected();
  return entry?.thread === thread && entry.pane === pane ? entry.read() : null;
}
