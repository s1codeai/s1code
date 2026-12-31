import { computed, context, signal, type Signal, type ViewRef } from "nsh";
import { mainFeed, sideFeed, type ThreadFeed } from "../../store/feed";
import { agentOf, isRelayed } from "../../store/session";
import { answerQuestion, answerSecret, cancelRun, declineSecret, dismissQuestion, implementPlan, stageMessage, updatePermission } from "../../store/threads";
import type { ActionResult, AnswerView, ItemView, PermissionMode, SecretValueView, ThreadRef, ThreadView, TurnView } from "../../store/types";
import { runsCompactCommand } from "./rows";

export type ThreadScope = {
  role: "main" | "side";
  selection: ThreadFeed["selection"];
  threadId: () => string | null;
  envId: () => string | null;
  thread: () => ThreadView | undefined;
  itemIds: () => string[];
  loadError: ThreadFeed["loadError"];
  loading: ThreadFeed["loading"];
  retry: ThreadFeed["retry"];
  turns: () => TurnView[];
  steerable: () => boolean;
  queued: () => ItemView[];
  item: (id: string) => ItemView | undefined;
  layout: ThreadFeed["layout"];
  rowItems: ThreadFeed["rowItems"];
  itemIdsOfKind: ThreadFeed["itemIdsOfKind"];
  localSends: () => number;
  stageMessage: typeof stageMessage;
  cancelRun: () => Promise<ActionResult>;
  updatePermission: (mode: PermissionMode) => Promise<ActionResult>;
  implementPlan: (text: string) => Promise<ActionResult>;
  answerQuestion: (requestId: string, answers: AnswerView[]) => Promise<ActionResult>;
  dismissQuestion: (requestId: string) => Promise<ActionResult>;
  answerSecret: (itemId: string, values: SecretValueView[]) => Promise<ActionResult>;
  declineSecret: (itemId: string) => Promise<ActionResult>;
  history: ThreadFeed["history"];
  toLatest: Signal<(() => void) | undefined>;
  viewport: Signal<ViewRef | undefined>;
  seek: Signal<string | undefined>;
  moves: Signal<number>;
  shifts: Signal<number>;
};

const missing = (): Promise<ActionResult> => Promise.resolve({ ok: false, code: "unknownThread" });

function scopeOf(role: ThreadScope["role"], feed: ThreadFeed): ThreadScope {
  const localSends = signal(0);
  const sent = (result: ActionResult) => {
    if (result.ok) localSends.update((count) => count + 1);
    return result;
  };
  const withThread = <A extends unknown[]>(run: (thread: ThreadRef, ...args: A) => Promise<ActionResult>) => (...args: A) => {
    const selected = feed.selection();
    return selected ? run(selected, ...args) : missing();
  };
  return {
    role,
    selection: feed.selection,
    threadId: feed.threadId,
    envId: feed.envId,
    thread: feed.thread,
    itemIds: feed.itemIds,
    loadError: feed.loadError,
    loading: feed.loading,
    retry: feed.retry,
    turns: feed.turns,
    steerable: computed(() => {
      const thread = feed.thread();
      return thread !== undefined && !isRelayed(thread) && agentOf(thread.agentId, thread.envId)?.capabilities.steer === true
        && !runsCompactCommand({ ...feed.rowItems(), turns: feed.turns() });
    }),
    queued: feed.queued,
    item: feed.item,
    layout: feed.layout,
    rowItems: feed.rowItems,
    itemIdsOfKind: feed.itemIdsOfKind,
    localSends,
    stageMessage: (target, text, options) => {
      const result = stageMessage(target, text, options);
      return options?.followUp === "queue" ? result : sent(result);
    },
    cancelRun: withThread(({ envId, threadId }) => cancelRun(envId, threadId)),
    updatePermission: withThread(({ envId, threadId }, mode: PermissionMode) => updatePermission(envId, threadId, mode)),
    async implementPlan(text) {
      const target = feed.selection();
      const thread = feed.thread();
      if (!thread) return missing();
      const result = await implementPlan(thread, text);
      return target === feed.selection() ? sent(result) : result;
    },
    answerQuestion: withThread(({ envId, threadId }, requestId: string, answers: AnswerView[]) => answerQuestion(envId, threadId, requestId, answers)),
    dismissQuestion: withThread(({ envId, threadId }, requestId: string) => dismissQuestion(envId, threadId, requestId)),
    answerSecret: withThread(({ envId, threadId }, itemId: string, values: SecretValueView[]) => answerSecret(envId, threadId, itemId, values)),
    declineSecret: withThread(({ envId, threadId }, itemId: string) => declineSecret(envId, threadId, itemId)),
    history: feed.history,
    toLatest: signal<(() => void) | undefined>(undefined),
    viewport: signal<ViewRef | undefined>(undefined),
    seek: signal<string | undefined>(undefined),
    moves: signal(0),
    shifts: signal(0),
  };
}

export const mainScope = scopeOf("main", mainFeed);
export const sideScope = scopeOf("side", sideFeed);

export const ThreadScopeContext = context<ThreadScope>(mainScope);

export function scopedTestId(scope: ThreadScope, id: string): string {
  return scope.role === "main" ? id : `side-${id}`;
}
