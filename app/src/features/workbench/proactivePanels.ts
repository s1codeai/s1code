import { watch } from "../../lib/reactive";
import { settingsOpen } from "../../shared/dialogs";
import { openPullRequest, openWorkbench, workbenchChoice, workbenchOpen } from "../../shared/panes";
import { currentThread, currentTurns } from "../../store/selection";
import { isOnline, settingsIn, threadKey } from "../../store/session";
import { requestDiffScope } from "./diff";

type Observation = {
  key: string;
  prUrl?: string;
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
      enabled: thread && settingsIn(thread.envId).diff.proactivePanels,
      inSettings: settingsOpen(),
    };
  }, ({ thread, turn, online, enabled, inSettings }) => {
    if (!thread || !enabled) {
      observed = undefined;
      return;
    }
    if (!online || inSettings || thread.archived) return;
    const key = threadKey(thread);
    const previous = observed?.key === key ? observed : undefined;
    const linked = thread.pullRequests[0];
    const newLink = linked && linked.url !== previous?.prUrl;
    const choice = workbenchChoice(thread.threadId);
    const sameTurn = previous?.turnId === turn?.turnId;
    const turnChoice = sameTurn && previous ? previous.choice : choice;
    const checkpoint = turn?.checkpointFiles;
    const settled = turn?.endedAt != null && thread.status === "completed" && checkpoint != null;
    const handledTurn = sameTurn && previous?.handledTurn === true;
    observed = { key, prUrl: linked?.url, turnId: turn?.turnId, handledTurn: settled || handledTurn, choice: turnChoice };
    if (workbenchOpen() || turnChoice !== choice) return;
    if (newLink) {
      openPullRequest(thread, linked);
      return;
    }
    if (!linked && settled && !handledTurn && checkpoint
      && (checkpoint.length >= 3 || checkpoint.reduce((total, file) => total + file.additions + file.deletions, 0) >= 50)) {
      requestDiffScope("base");
      openWorkbench("changes");
    }
  });
}
