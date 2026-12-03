import { context } from "nsh";
import {
  answerQuestion,
  answerQuestionFor,
  cancelRun,
  cancelRunFor,
  currentEnvId,
  currentItemIds,
  currentThread,
  currentThreadId,
  currentTurns,
  implementPlan,
  implementPlanFor,
  item,
  itemForRowLayout,
  loadOlder,
  loadOlderSubagent,
  sendMessage,
  sendMessageTo,
  setPlanMode,
  setPlanModeFor,
  subagentEnvId,
  subagentItem,
  subagentItemForRowLayout,
  subagentItemIds,
  subagentThread,
  subagentThreadId,
  subagentTurns,
  updateModel,
  updateModelFor,
  updatePermission,
  updatePermissionFor,
  type ActionResult,
  type AnswerView,
  type ItemView,
  type PermissionMode,
  type ThreadView,
  type TurnView,
} from "../../store/client";

export type ThreadScope = {
  role: "main" | "side";
  threadId: () => string | null;
  envId: () => string | null;
  thread: () => ThreadView | undefined;
  itemIds: () => string[];
  turns: () => TurnView[];
  item: (id: string) => ItemView | undefined;
  itemForRowLayout: (id: string) => ItemView | undefined;
  sendMessage: (text: string) => Promise<ActionResult>;
  cancelRun: () => Promise<ActionResult>;
  updateModel: (model: string, effort: string) => Promise<ActionResult>;
  updatePermission: (mode: PermissionMode) => Promise<ActionResult>;
  setPlanMode: (plan: boolean) => Promise<ActionResult>;
  implementPlan: (text: string) => Promise<ActionResult>;
  answerQuestion: (requestId: string, answers: AnswerView[]) => Promise<ActionResult>;
  loadOlder: () => Promise<void>;
};

export const mainScope: ThreadScope = {
  role: "main",
  threadId: currentThreadId,
  envId: currentEnvId,
  thread: currentThread,
  itemIds: currentItemIds,
  turns: currentTurns,
  item,
  itemForRowLayout,
  sendMessage,
  cancelRun,
  updateModel,
  updatePermission,
  setPlanMode,
  implementPlan,
  answerQuestion,
  loadOlder,
};

function missing(): Promise<ActionResult> {
  return Promise.resolve({ ok: false, code: "unknownThread" });
}

export const sideScope: ThreadScope = {
  role: "side",
  threadId: subagentThreadId,
  envId: subagentEnvId,
  thread: subagentThread,
  itemIds: subagentItemIds,
  turns: subagentTurns,
  item: subagentItem,
  itemForRowLayout: subagentItemForRowLayout,
  sendMessage: (text) => {
    const envId = subagentEnvId();
    const threadId = subagentThreadId();
    return envId && threadId ? sendMessageTo(envId, threadId, text) : missing();
  },
  cancelRun: () => {
    const envId = subagentEnvId();
    const threadId = subagentThreadId();
    return envId && threadId ? cancelRunFor(envId, threadId) : missing();
  },
  updateModel: (model, effort) => {
    const envId = subagentEnvId();
    const threadId = subagentThreadId();
    return envId && threadId ? updateModelFor(envId, threadId, model, effort) : missing();
  },
  updatePermission: (mode) => {
    const envId = subagentEnvId();
    const threadId = subagentThreadId();
    return envId && threadId ? updatePermissionFor(envId, threadId, mode) : missing();
  },
  setPlanMode: (plan) => {
    const envId = subagentEnvId();
    const threadId = subagentThreadId();
    return envId && threadId ? setPlanModeFor(envId, threadId, plan) : missing();
  },
  implementPlan: (text) => {
    const thread = subagentThread();
    return thread ? implementPlanFor(thread, text) : missing();
  },
  answerQuestion: (requestId, answers) => {
    const envId = subagentEnvId();
    const threadId = subagentThreadId();
    return envId && threadId ? answerQuestionFor(envId, threadId, requestId, answers) : missing();
  },
  loadOlder: loadOlderSubagent,
};

export const ThreadScopeContext = context<ThreadScope>(mainScope);

export function scopedTestId(scope: ThreadScope, id: string): string {
  return scope.role === "main" ? id : `side-${id}`;
}
