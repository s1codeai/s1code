import { computed } from "nsh";
import { t } from "nsh/i18n";
import { appendDraftContext, draftOf, setDraft } from "../../shared/drafts";
import { report, reportAsync } from "../../shared/feedback";
import type { FollowUp, TaskRowView, ThreadView } from "../../store/types";
import { answerTask, createTask, newTaskId, workstreamBook } from "../../store/workstreams";
import type { ReplyTarget, SendAction } from "../composer/ComposerBar";
import { taskItem } from "./items";
import { isTaskOpen, leaveTask, newTaskDraft, openTask, quoteTask, startTask, taskQuote, taskView } from "./taskView";

type Talk = { reply: ReplyTarget; placeholder: string; draftKey?: string; action?: SendAction; send: (text: string, mode: FollowUp | undefined, say: (text: string) => void) => void };

export function createTaskTalk(project: () => ThreadView | undefined) {
  const book = workstreamBook(() => (taskView(project()) ? project() : undefined));
  const task = computed((): TaskRowView | undefined => {
    const view = taskView(project());
    return view?.kind === "task" ? book().tasks.find((row) => row.taskId === view.taskId) : undefined;
  });
  const fresh = (owner: ThreadView): Talk => ({
    reply: { testID: "task-talk", icon: "plus", label: t("task.new"), removeLabel: t("common.close"), onRemove: () => leaveTask(owner) },
    placeholder: t("task.newPlaceholder"),
    draftKey: newTaskDraft(owner),
    action: { icon: "arrow-up", label: t("task.save"), alternate: { label: t("task.saveAndStart"), detail: (key) => t("task.startKey", { key }) } },
    send: (text, mode) => {
      const taskId = newTaskId();
      setDraft(newTaskDraft(owner), "");
      openTask(owner, taskId);
      void reportAsync(createTask(owner, taskId, text, mode === "steer").then((result) => {
        if (!result.ok && isTaskOpen(owner, taskId)) startTask(owner, draftOf(newTaskDraft(owner)) || text);
        return result;
      }));
    },
  });
  const about = (owner: ThreadView, row: TaskRowView): Talk => {
    const quote = taskQuote(owner);
    return {
      reply: {
        testID: "task-talk", icon: quote ? "reply" : "check-circle", label: quote ?? row.title,
        removeLabel: quote ? t("task.unquote") : t("common.close"),
        onRemove: () => (quote ? quoteTask(owner, null) : leaveTask(owner)),
      },
      placeholder: row.question ? t("task.answerPlaceholder") : t("task.talkPlaceholder"),
      send: (text, _, say) => {
        if (row.question && !quote) {
          setDraft(owner, "");
          return void reportAsync(answerTask(owner, row.taskId, text));
        }
        if (!appendDraftContext(owner, taskItem(row, quote))) return report({ ok: false });
        leaveTask(owner, false);
        say(draftOf(owner));
      },
    };
  };
  return computed((): Talk | undefined => {
    const owner = project();
    const view = taskView(owner);
    if (!owner || !view) return undefined;
    if (view.kind === "new") return fresh(owner);
    const row = task();
    return row && about(owner, row);
  });
}
