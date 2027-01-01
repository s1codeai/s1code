import { watch } from "../../lib/reactive";
import { toolPanel } from "../../shared/layout";
import { diffPrefs } from "../../shared/diffPrefs";
import { settingsOpen } from "../../shared/dialogs";
import { hasWorkbench, openThreadPullRequests, openWorkbench, workbenchChoice, workbenchOpen } from "../../shared/panes";
import { currentThread, currentTurns } from "../../store/selection";
import { isOnline, threadKey } from "../../store/session";
import { requestDiffScope } from "./diff";

type Observation = {
  key: string;
  prUrls: Set<string>;
  turnId?: string;
  handledTurn: boolean;
  choice: ReturnType<typeof workbenchChoice>;
};

export function trackProactivePanels() {
  let observed: Observation | undefined;
  watch(() => {
    const thread = currentThread();
    return {
      thread,
      turn: currentTurns().at(-1),
      online: Boolean(thread && isOnline(thread.envId)),
      enabled: diffPrefs().proactivePanels,
      inSettings: settingsOpen(),
    };
  }, ({ thread, turn, online, enabled, inSettings }) => {
    if (!thread || !enabled || !hasWorkbench(thread)) {
      observed = undefined;
      return;
    }
    if (!online || inSettings || thread.archived) return;
    const key = threadKey(thread);
    const previous = observed?.key === key ? observed : undefined;
    const prUrls = new Set(thread.pullRequests.map((link) => link.url));
    const newLink = thread.pullRequests.some((link) => !previous?.prUrls.has(link.url));
    const choice = workbenchChoice(thread);
    const sameTurn = previous?.turnId === turn?.turnId;
    const turnChoice = sameTurn && previous ? previous.choice : choice;
    const checkpoint = turn?.checkpointFiles;
    const settled = turn?.endedAt != null && thread.status === "completed" && checkpoint != null;
    const handledTurn = sameTurn && previous?.handledTurn === true;
    observed = { key, prUrls, turnId: turn?.turnId, handledTurn: settled || handledTurn, choice: turnChoice };
    if (!previous || workbenchOpen() || toolPanel() || turnChoice !== choice) return;
    if (newLink) {
      openThreadPullRequests(thread);
      return;
    }
    if (!prUrls.size && settled && !handledTurn && checkpoint
      && (checkpoint.length >= 3 || checkpoint.reduce((total, file) => total + file.additions + file.deletions, 0) >= 50)) {
      requestDiffScope("base");
      openWorkbench("changes");
    }
  });
}
