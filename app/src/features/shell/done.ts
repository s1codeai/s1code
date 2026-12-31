import { signal } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { isDone, threadOf } from "../../store/session";
import { markDone, putBack, setPinned, watchPullRequest } from "../../store/threads";
import { currentEnvId, currentThread, currentThreadId, draftSession, isComposingNew, startNewThread } from "../../store/selection";
import type { ActionResult, ThreadRef, ThreadView } from "../../store/types";
import { reportAsync } from "../../shared/feedback";
import { offerUndo } from "../../shared/notices";
import { threadTitle } from "../../shared/names";
import { threadsAfter } from "../sidebar/order";
import { letLeave } from "../sidebar/view";
import { revealThread } from "./navigation";

type Departure = { from: ThreadView; after?: ThreadRef[]; landed?: string; withdraw?: () => void };

const departing = signal<Departure[]>([]);

const place = () => `${currentEnvId()}:${currentThreadId()}:${isComposingNew()}:${draftSession()}`;
const viewing = (thread: ThreadRef) => currentThreadId() === thread.threadId && currentEnvId() === thread.envId;
const doneNow = (thread: ThreadRef) => {
  const shown = threadOf(thread.threadId, thread.envId);
  return !shown || isDone(shown);
};

function leave(departure: Departure, after: ThreadRef[]) {
  const next = after.map(({ threadId, envId }) => threadOf(threadId, envId)).find((thread) => thread && !isDone(thread));
  if (next) revealThread(next);
  else startNewThread({ envId: departure.from.envId, projectId: departure.from.projectId });
  departure.landed = place();
}

function settle(departure: Departure) {
  if (departure.after && viewing(departure.from)) leave(departure, departure.after);
  departure.withdraw = offerPutBack(departure);
}

export function trackDone() {
  watch(() => departing().filter((departure) => !departure.withdraw && doneNow(departure.from)), (gone) => gone.forEach(settle));
}

async function putBackAsBefore(thread: ThreadView): Promise<ActionResult> {
  const results = [await (thread.pinned ? setPinned(thread, true, thread.pinnedAt) : putBack(thread))];
  for (const pr of thread.pullRequests.filter((link) => link.watching)) results.push(await watchPullRequest(thread, pr, true));
  return results.find((result) => !result.ok) ?? { ok: true };
}

function offerPutBack({ from: thread, landed }: Departure) {
  return offerUndo({
    key: "done",
    icon: "check",
    text: (count) => count > 1 ? t("notice.done.many", { count }) : t("notice.done.one", { title: threadTitle(thread) }),
    undo: () => {
      const back = landed !== undefined && landed === place();
      void reportAsync(putBackAsBefore(thread));
      if (back) revealThread(thread);
    },
  });
}

async function markDoneAndLeave(live: ThreadView): Promise<ActionResult> {
  const thread = { ...live };
  letLeave(thread);
  const departure: Departure = { from: thread, after: viewing(thread) ? threadsAfter(thread) : undefined };
  departing.update((all) => [...all, departure]);
  const result = await markDone(thread);
  departing.update((all) => all.filter((entry) => entry !== departure));
  if (result.ok) {
    if (!departure.withdraw) settle(departure);
    return result;
  }
  departure.withdraw?.();
  if (departure.landed !== undefined && departure.landed === place()) revealThread(thread);
  return result;
}

export function markDoneWithUndo(thread?: ThreadView) {
  const target = thread ?? currentThread();
  if (target) void reportAsync(markDoneAndLeave(target));
}
