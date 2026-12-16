import { context, signal } from "nsh";
import { report } from "../../shared/feedback";
import { mainFeed, sideFeed, type ThreadFeed } from "../../store/feed";
import { answerQuestion, answerSecret, cancelRun, declineSecret, implementPlan, sendMessage, updateModel, updatePermission } from "../../store/threads";
import type { ActionResult, AnswerView, FollowUp, ItemView, ModelSelectionView, PermissionMode, SecretValueView, ThreadRef, ThreadView, TurnView } from "../../store/types";

export type ThreadScope = {
  role: "main" | "side";
  threadId: () => string | null;
  envId: () => string | null;
  thread: () => ThreadView | undefined;
  itemIds: () => string[];
  loadError: ThreadFeed["loadError"];
  turns: () => TurnView[];
  queued: () => ItemView[];
  item: (id: string) => ItemView | undefined;
  itemForRowLayout: (id: string) => ItemView | undefined;
  lastSentId: () => string | undefined;
  sendMessage: (text: string, freshContext?: boolean, followUp?: FollowUp) => Promise<ActionResult>;
  cancelRun: () => Promise<ActionResult>;
  updateModel: (choice: ModelSelectionView) => Promise<ActionResult>;
  updatePermission: (mode: PermissionMode) => Promise<ActionResult>;
  implementPlan: (text: string) => Promise<ActionResult>;
  answerQuestion: (requestId: string, answers: AnswerView[]) => Promise<ActionResult>;
  answerSecret: (itemId: string, values: SecretValueView[]) => Promise<ActionResult>;
  declineSecret: (itemId: string) => Promise<ActionResult>;
  loadOlder: () => Promise<void>;
};

const missing = (): Promise<ActionResult> => Promise.resolve({ ok: false, code: "unknownThread" });

function scopeOf(role: ThreadScope["role"], feed: ThreadFeed): ThreadScope {
  const lastSentId = signal<string>();
  const sent = async (result: Promise<ActionResult>) => {
    const target = feed.selection();
    const response = await result;
    if (response.ok && response.id && target === feed.selection()) lastSentId.set(response.id);
    return response;
  };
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
    loadError: feed.loadError,
    turns: feed.turns,
    queued: feed.queued,
    item: feed.item,
    itemForRowLayout: feed.itemForRowLayout,
    lastSentId: () => lastSentId(),
    sendMessage: withThread(({ envId, threadId }, text: string, freshContext?: boolean, followUp?: FollowUp) =>
      sent(sendMessage(envId, threadId, text, { freshContext, followUp, withAttachments: true }))),
    cancelRun: withThread(({ envId, threadId }) => cancelRun(envId, threadId)),
    updateModel: withThread(({ envId, threadId }, choice: ModelSelectionView) => updateModel(envId, threadId, choice)),
    updatePermission: withThread(({ envId, threadId }, mode: PermissionMode) => updatePermission(envId, threadId, mode)),
    implementPlan(text) {
      const thread = feed.thread();
      return thread ? sent(implementPlan(thread, text)) : missing();
    },
    answerQuestion: withThread(({ envId, threadId }, requestId: string, answers: AnswerView[]) => answerQuestion(envId, threadId, requestId, answers)),
    answerSecret: withThread(({ envId, threadId }, itemId: string, values: SecretValueView[]) => answerSecret(envId, threadId, itemId, values)),
    declineSecret: withThread(({ envId, threadId }, itemId: string) => declineSecret(envId, threadId, itemId)),
    loadOlder: () => feed.loadOlder(report),
  };
}

export const mainScope = scopeOf("main", mainFeed);
export const sideScope = scopeOf("side", sideFeed);

export const ThreadScopeContext = context<ThreadScope>(mainScope);

export function scopedTestId(scope: ThreadScope, id: string): string {
  return scope.role === "main" ? id : `side-${id}`;
}
