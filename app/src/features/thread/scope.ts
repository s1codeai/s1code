import { context } from "nsh";
import { report } from "../../shared/feedback";
import { mainFeed, sideFeed, type ThreadFeed } from "../../store/feed";
import { answerQuestion, cancelRun, implementPlan, sendMessage, updateModel, updatePermission } from "../../store/threads";
import type { ActionResult, AnswerView, ItemView, ModelSelectionView, PermissionMode, ThreadRef, ThreadView, TurnView } from "../../store/types";

export type ThreadScope = {
  role: "main" | "side";
  threadId: () => string | null;
  envId: () => string | null;
  thread: () => ThreadView | undefined;
  itemIds: () => string[];
  turns: () => TurnView[];
  item: (id: string) => ItemView | undefined;
  itemForRowLayout: (id: string) => ItemView | undefined;
  sendMessage: (text: string, freshContext?: boolean) => Promise<ActionResult>;
  cancelRun: () => Promise<ActionResult>;
  updateModel: (choice: ModelSelectionView) => Promise<ActionResult>;
  updatePermission: (mode: PermissionMode) => Promise<ActionResult>;
  implementPlan: (text: string) => Promise<ActionResult>;
  answerQuestion: (requestId: string, answers: AnswerView[]) => Promise<ActionResult>;
  loadOlder: () => Promise<void>;
};

const missing = (): Promise<ActionResult> => Promise.resolve({ ok: false, code: "unknownThread" });

function scopeOf(role: ThreadScope["role"], feed: ThreadFeed): ThreadScope {
  const withThread = <A extends unknown[]>(run: (thread: ThreadRef, ...args: A) => Promise<ActionResult>) => (...args: A) => {
    const selected = feed.selection();
    return selected ? run(selected, ...args) : missing();
  };
  return {
    role,
    threadId: feed.threadId,
    envId: feed.envId,
    thread: feed.thread,
    itemIds: feed.itemIds,
    turns: feed.turns,
    item: feed.item,
    itemForRowLayout: feed.itemForRowLayout,
    sendMessage: withThread(({ envId, threadId }, text: string, freshContext?: boolean) => sendMessage(envId, threadId, text, freshContext, undefined, true)),
    cancelRun: withThread(({ envId, threadId }) => cancelRun(envId, threadId)),
    updateModel: withThread(({ envId, threadId }, choice: ModelSelectionView) => updateModel(envId, threadId, choice)),
    updatePermission: withThread(({ envId, threadId }, mode: PermissionMode) => updatePermission(envId, threadId, mode)),
    implementPlan(text) {
      const thread = feed.thread();
      return thread ? implementPlan(thread, text) : missing();
    },
    answerQuestion: withThread(({ envId, threadId }, requestId: string, answers: AnswerView[]) => answerQuestion(envId, threadId, requestId, answers)),
    loadOlder: () => feed.loadOlder(report),
  };
}

export const mainScope = scopeOf("main", mainFeed);
export const sideScope = scopeOf("side", sideFeed);

export const ThreadScopeContext = context<ThreadScope>(mainScope);

export function scopedTestId(scope: ThreadScope, id: string): string {
  return scope.role === "main" ? id : `side-${id}`;
}
