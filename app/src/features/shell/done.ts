import { signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { isDone, threadOf } from "../../store/session";
import { markDone, putBack, setPinned, watchPullRequest } from "../../store/threads";
import { currentEnvId, currentThread, currentThreadId, draftSession, isComposingNew, startNewThread } from "../../store/selection";
import type { ActionResult, ThreadRef, ThreadView } from "../../store/types";
import { prefs } from "../settings/prefs";
import { confirmAndRunIf } from "../../shared/confirm";
import { reportAsync } from "../../shared/feedback";
import { offerUndo } from "../../shared/notices";
import { threadTitle } from "../../shared/names";
import { openFolderOf, threadsAfter } from "../sidebar/order";
import { letLeave } from "../sidebar/view";
import { revealThread } from "./navigation";

type Departure = { from: ThreadView; after: ThreadRef[]; landed?: string };

const departing = signal<Departure | null>(null);

const place = () => `${currentEnvId()}:${currentThreadId()}:${isComposingNew()}:${draftSession()}`;
const viewing = (thread: ThreadRef) => currentThreadId() === thread.threadId && currentEnvId() === thread.envId;
const doneNow = (thread: ThreadRef) => {
  const shown = threadOf(thread.threadId, thread.envId);
  return !shown || isDone(shown);
};

function leave(departure: Departure) {
  const next = departure.after.map(({ threadId, envId }) => threadOf(threadId, envId)).find((thread) => thread && !isDone(thread));
  if (next) {
    openFolderOf(next);
    revealThread(next);
  } else {
    startNewThread({ envId: departure.from.envId, projectId: departure.from.projectId });
  }
  departure.landed = place();
}

export function trackDone() {
  watch(() => {
    const departure = departing();
    return departure && !departure.landed && viewing(departure.from) && doneNow(departure.from) ? departure : null;
  }, (departure) => {
    if (departure) leave(departure);
  });
}

async function putBackAsBefore(thread: ThreadView): Promise<ActionResult> {
  const results = [await (thread.pinned ? setPinned(thread, true) : putBack(thread))];
  for (const pr of thread.pullRequests.filter((link) => link.watching)) results.push(await watchPullRequest(thread, pr, true));
  return results.find((result) => !result.ok) ?? { ok: true };
}

function offerPutBack(thread: ThreadView, landed?: string) {
  offerUndo({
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
  const undoable = !prefs().confirmArchive;
  letLeave(thread);
  if (!viewing(thread)) {
    const marked = await markDone(thread);
    if (marked.ok && undoable) offerPutBack(thread);
    return marked;
  }
  const departure: Departure = { from: thread, after: threadsAfter(thread) };
  departing.set(departure);
  const result = await markDone(thread);
  if (untracked(departing) === departure) departing.set(null);
  if (result.ok && !departure.landed && viewing(thread)) leave(departure);
  if (!result.ok && departure.landed === place()) revealThread(thread);
  if (result.ok && undoable) offerPutBack(thread, departure.landed);
  return result;
}

export async function markDoneWithConfirm(thread?: ThreadView) {
  const target = thread ?? currentThread();
  if (!target) return;
  await confirmAndRunIf(prefs().confirmArchive, {
    title: t("done.confirmTitle"),
    target: { icon: "chat", name: threadTitle(target) },
    body: t("done.confirmBody"),
    action: t("thread.markDone"),
  }, () => markDoneAndLeave(target));
}
