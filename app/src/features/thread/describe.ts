import { t } from "nsh/i18n";
import { formatDuration, formatWholeSeconds, joinParts, slot, splitAtSlot, tn } from "../../i18n/format";
import { currentThread } from "../../store/selection";
import { threadOf } from "../../store/session";
import { plainContextText } from "../../store/threads";
import type { ActionCode, ApprovalView, DelegationStatus, ItemLayout, ItemView, SecretStatus, SystemCode, ThreadView } from "../../store/types";
import { agentName } from "../../shared/names";
import { canKeepLive, isLive, traceNames } from "./rows";
import { baseName, relativePath } from "./paths";
import { externalWebLink } from "./open";
import { s1ToolName, s1ToolText } from "./s1tools";

export type TrailerTone = "4" | "warning" | "destructive";

export type StepText = {
  verb: string;
  object?: string;
  who?: string;
  trailer?: string;
  trailerTone?: TrailerTone;
  duration?: string;
  summary?: string;
  path?: boolean;
  added?: number;
  removed?: number;
  live: boolean;
  waiting?: boolean;
  expandable: boolean;
};

type Verb = { live: () => string; done: () => string };

const verbs: Record<ActionCode, Verb> = {
  read: { live: () => t("step.reading"), done: () => t("step.read") },
  search: { live: () => t("step.searching"), done: () => t("step.searched") },
  list: { live: () => t("step.listing"), done: () => t("step.listed") },
  edit: { live: () => t("step.editing"), done: () => t("step.edited") },
  create: { live: () => t("step.creating"), done: () => t("step.created") },
  delete: { live: () => t("step.deleting"), done: () => t("step.deleted") },
  move: { live: () => t("step.moving"), done: () => t("step.moved") },
  execute: { live: () => t("step.running"), done: () => t("step.ran") },
  delegate: { live: () => t("step.delegating"), done: () => t("step.delegated") },
  fetch: { live: () => t("step.fetching"), done: () => t("step.fetched") },
  call: { live: () => t("step.calling"), done: () => t("step.called") },
};

function actionVerb(action: ActionCode | null | undefined, live: boolean): string {
  const verb = verbs[action ?? "call"];
  return live ? verb.live() : verb.done();
}

const systemTexts: Record<SystemCode, () => string> = {
  interrupted: () => t("system.interrupted"),
  restartContinuation: () => t("system.restartContinuation"),
  agentExited: () => t("system.agentExited"),
  agentError: () => t("system.agentError"),
  dispatchInvalidated: () => t("system.dispatchInvalidated"),
  agentDisabled: () => t("system.agentDisabled"),
  agentNotFound: () => t("system.agentNotFound"),
  agentNotInstalled: () => t("system.agentNotInstalled"),
  agentAuthRequired: () => t("system.authRequired"),
  sideChatContext: () => t("system.sideChatContext"),
  branchNotRenamed: () => t("system.branchNotRenamed"),
  worktreeSubmodulesFailed: () => t("system.worktreeSubmodulesFailed"),
  cloudAgentContinues: () => t("system.cloudAgentContinues"),
};

function systemText(code: SystemCode | null | undefined): string {
  return code ? systemTexts[code]() : t("system.unknown");
}

export function childFor(item: ItemLayout): ThreadView | undefined {
  return item.childThreadId ? threadOf(item.childThreadId) : undefined;
}

export type SubagentStatus = DelegationStatus | "dispatched";

export function childStatus(item?: ItemLayout, child = item && childFor(item)): SubagentStatus {
  if (item?.status === "failed" || item?.status === "cancelled") return item.status;
  const status = item?.taskStatus;
  if (status === "completed" || status === "failed" || status === "cancelled" || status === "interrupted") return status;
  if (child?.delegationResult) return child.delegationResult.status;
  if (child?.status === "waitingApproval") return "waiting";
  if (child && child.status !== "idle") return child.status;
  if (status) return status;
  if (item?.kind === "generic" && item.tool === "spawnAgent" && item.status === "completed") return "dispatched";
  if (item?.kind === "generic" && item.status !== "pending") return item.status;
  return "queued";
}

const activeStatuses = new Set<SubagentStatus>(["queued", "starting", "running", "waiting"]);

export function subagentActive(item: ItemLayout): boolean {
  return activeStatuses.has(childStatus(item));
}

function firstLine(text: string): string {
  return /\S[^\n]*/.exec(text)?.[0].trimEnd() ?? "";
}

export function thoughtLine(text: string): string {
  let heading: string | undefined;
  if (text.includes("**")) {
    for (const match of text.matchAll(/^\*\*(.+?)\*\*\s*$/gm)) heading = match[1]?.trim();
  }
  if (heading) return heading;
  const line = firstLine(text).replace(/^#+\s+/, "");
  return /^.+?[.!?。！？](?=\s|$)/.exec(line)?.[0] ?? line;
}

const delegationStatuses: Record<SubagentStatus, { text: () => string; tone: TrailerTone }> = {
  dispatched: { text: () => t("delegation.dispatched"), tone: "4" },
  queued: { text: () => t("delegation.queued"), tone: "4" },
  starting: { text: () => t("delegation.starting"), tone: "4" },
  running: { text: () => t("delegation.running"), tone: "4" },
  waiting: { text: () => t("delegation.waiting"), tone: "4" },
  interrupted: { text: () => t("delegation.interrupted"), tone: "destructive" },
  completed: { text: () => t("delegation.completed"), tone: "4" },
  failed: { text: () => t("delegation.failed"), tone: "destructive" },
  cancelled: { text: () => t("delegation.stopped"), tone: "destructive" },
};

export function delegationStatus(status: SubagentStatus): { text: string; tone: TrailerTone } {
  const { text, tone } = delegationStatuses[status];
  return { text: text(), tone };
}

function outcomeText(item: ItemView): string | undefined {
  if (item.status === "failed") return t("step.failed");
  return item.status === "cancelled" ? t("step.stopped") : undefined;
}

function compactionVerb(status: ItemView["status"], live: boolean): string {
  if (live) return t("step.compacting");
  if (status === "failed") return t("step.compactFailed");
  return status === "cancelled" ? t("step.compactStopped") : t("step.compacted");
}

function readTrailer(item: ItemView): string | undefined {
  return item.lines != null ? tn("step.lines", item.lines) : undefined;
}

function ranTrailer(item: ItemView, live: boolean): string | undefined {
  return item.durationMs != null && !live ? formatDuration(item.durationMs) : undefined;
}

function searchTrailer(item: ItemView): string | undefined {
  if (item.matches == null) return undefined;
  if (item.files != null && item.files > 1) return t("step.matchesInFiles", { count: item.matches, files: item.files });
  if (item.files === 1) return tn("step.matchesInOneFile", item.matches);
  return tn("step.matches", item.matches);
}

function sourceCount(item: ItemView): string | undefined {
  if (!item.webSearch) return undefined;
  const urls = new Set(item.webResults.map(result => externalWebLink(result.url)).filter(Boolean));
  return urls.size ? tn("step.sources", urls.size) : undefined;
}

function toolName(tool: string): string {
  const mcp = /^mcp__(.+?)__(.+)$/.exec(tool);
  return mcp ? `${mcp[1]}/${mcp[2]}` : tool;
}

function editObject(item: ItemView, path: (name: string) => string): string {
  if (item.action === "move" && item.newPath && item.newPath !== item.path) {
    return t("step.moveTarget", { from: path(item.path), to: path(item.newPath) });
  }
  return path(item.newPath ?? item.path);
}

function planText(item: ItemView): StepText {
  const done = item.entries.filter((entry) => entry.status === "completed").length;
  const current = item.entries.find(entry => entry.status === "inProgress") ??
    item.entries.find(entry => entry.status === "pending");
  return { verb: t("step.tasks", { done, total: item.entries.length }), object: current?.content, live: false, expandable: item.entries.length > 0 };
}

type StepPaths = { root?: string; names?: ReadonlyMap<string, string> };

export function describeItem(item: ItemView, approval: ApprovalView | undefined, expanded = false, tail = false, paths: StepPaths = {}): StepText {
  const live = !approval && (isLive(item) || (tail && canKeepLive(item)));
  const workspacePath = (path: string) => relativePath(path, paths.root);
  const file = (path: string) => expanded ? workspacePath(path) : paths.names?.get(workspacePath(path)) ?? baseName(path);
  if (approval && item.kind !== "execCommand") {
    return {
      verb: t("step.awaitingApproval"),
      object: approval.path ? workspacePath(approval.path) : approval.title ?? workspacePath(item.target),
      waiting: true,
      live: false,
      expandable: false,
    };
  }
  const outcome = outcomeText(item);
  const outcomeTone = item.status === "failed" ? "destructive" : "4";
  switch (item.kind) {
    case "thought": {
      if (live) {
        const preview = expanded ? "" : thoughtLine(item.text);
        return { verb: t("step.thinking"), object: preview || undefined, live: true, expandable: item.text.length > 0 };
      }
      const duration = item.durationMs != null && item.durationMs >= 500 ? formatWholeSeconds(item.durationMs) : undefined;
      return { verb: t("step.thought"), object: duration, live: false, expandable: item.text.length > 0 };
    }
    case "plan":
      return planText(item);
    case "system":
      return { verb: systemText(item.systemCode), live: false, expandable: !!item.systemDetail };
    case "readSearch": {
      const read = item.action === "read";
      return {
        verb: actionVerb(item.action, live),
        object: read ? file(item.target) : workspacePath(item.target),
        path: read || item.action === "list",
        trailer: outcome ?? (read ? readTrailer(item) : searchTrailer(item)),
        trailerTone: outcomeTone,
        live,
        expandable: !!item.viewedImage || item.preview.length > 0 || item.locations.length > 0,
      };
    }
    case "editDiff":
      return {
        verb: actionVerb(item.action, live),
        object: editObject(item, file),
        path: true,
        trailer: outcome,
        trailerTone: outcomeTone,
        added: !live && item.status === "completed" && item.action !== "move" ? item.added : undefined,
        removed: live || item.action === "create" || item.action === "move" ? undefined : item.removed,
        live,
        expandable: item.hunks.length > 0,
      };
    case "execCommand": {
      if (approval) {
        const sentence = splitAtSlot(t("step.waitApproval", { command: slot }));
        return {
          verb: sentence.before,
          object: item.command,
          trailer: sentence.after || undefined,
          waiting: true,
          trailerTone: "4",
          live: false,
          expandable: false,
        };
      }
      const cancelled = item.status === "cancelled";
      const failed = item.status === "failed";
      const duration = ranTrailer(item, live);
      return {
        verb: cancelled ? t("step.stopped") : actionVerb("execute", live),
        object: live ? item.program ?? t("step.commandProgram") : item.command,
        trailer: failed ? outcome : duration,
        trailerTone: outcomeTone,
        duration: failed ? duration : undefined,
        live,
        expandable: true,
      };
    }
    case "generic": {
      const s1 = s1ToolName(item.tool, item.target || undefined);
      if (s1) {
        return {
          verb: s1ToolText(s1, live, item.browserShown),
          trailer: outcome,
          trailerTone: outcomeTone,
          live,
          expandable: !!item.viewedImage || item.preview.length > 0 || item.images.length > 0 || item.webResults.length > 0,
        };
      }
      if (item.tool === "context_compaction") {
        return { verb: compactionVerb(item.status, live), object: item.status === "failed" ? item.preview || undefined : undefined, live, expandable: false };
      }
      const call = (item.action ?? "call") === "call" && item.tool.length > 0;
      const target = item.target && item.target !== item.tool ? workspacePath(item.target) : undefined;
      return {
        verb: actionVerb(item.action, live),
        who: call ? toolName(item.tool) : undefined,
        object: call ? target : workspacePath(item.target),
        trailer: outcome ?? sourceCount(item),
        trailerTone: outcomeTone,
        live,
        expandable: !!item.viewedImage || item.preview.length > 0 || item.images.length > 0 || item.webResults.length > 0,
      };
    }
    case "question": {
      const dismissed = item.status === "cancelled" || item.status === "failed";
      return {
        verb: live ? t("step.asking") : t("step.asked"),
        object: item.questions.map((question) => question.question).join(" · "),
        trailer: dismissed ? t("question.dismissed") : undefined,
        trailerTone: "4",
        live,
        expandable: item.answers.length > 0,
      };
    }
    case "secretRequest": {
      const status = item.secret?.status ?? "pending";
      return {
        verb: live ? t("step.secretAsking") : t("step.secretAsked"),
        object: item.secret?.label,
        trailer: secretTrailers[status](),
        trailerTone: "4",
        live,
        expandable: false,
      };
    }
    case "userMsg": {
      const text = plainContextText(item.text);
      return { verb: t("step.delegationResult"), object: expanded ? text : firstLine(text), live: false, expandable: text.length > 0 };
    }
    case "delegation": {
      const child = childStatus(item);
      const live = child === "running" || child === "starting";
      const status = delegationStatus(child);
      return {
        verb: actionVerb("delegate", live),
        who: agentName(item.agentId, childFor(item)?.envId ?? currentThread()?.envId ?? ""),
        object: item.target,
        trailer: status.text,
        trailerTone: status.tone,
        live,
        expandable: item.conclusion != null || item.childThreadId != null,
      };
    }
    default:
      return { verb: actionVerb(item.action, live), object: item.target, live, expandable: false };
  }
}

const secretTrailers: Record<SecretStatus, () => string | undefined> = {
  pending: () => undefined,
  saved: () => t("secret.saved"),
  declined: () => t("secret.declined"),
  cancelled: () => t("secret.ended"),
};

type Category = Exclude<ActionCode, "create" | "move" | "delete"> | "web" | "thought" | "plan" | "question" | "secret" | "system" | "userMsg";

const categories: Record<Category, { priority: number; label: (count: number) => string }> = {
  edit: { priority: 0, label: count => tn("explore.edits", count) },
  execute: { priority: 0, label: count => tn("explore.commands", count) },
  delegate: { priority: 0, label: count => tn("explore.agents", count) },
  read: { priority: 1, label: count => tn("explore.reads", count) },
  search: { priority: 1, label: count => tn("explore.searches", count) },
  web: { priority: 1, label: count => tn("explore.web", count) },
  list: { priority: 1, label: count => tn("explore.lists", count) },
  fetch: { priority: 1, label: count => tn("explore.pages", count) },
  call: { priority: 2, label: count => tn("explore.calls", count) },
  thought: { priority: 2, label: count => tn("explore.thoughts", count) },
  plan: { priority: 2, label: count => tn("explore.plans", count) },
  question: { priority: 2, label: count => tn("explore.questions", count) },
  secret: { priority: 2, label: count => tn("explore.secrets", count) },
  system: { priority: 2, label: count => tn("explore.events", count) },
  userMsg: { priority: 2, label: count => tn("explore.messages", count) },
};

function category(item: ItemLayout): Category {
  switch (item.kind) {
    case "thought": case "plan": case "question": case "system": case "userMsg": return item.kind;
    case "secretRequest": return "secret";
    case "delegation": return "delegate";
    case "execCommand": return "execute";
    case "editDiff": return "edit";
    default: {
      const action = item.action ?? "call";
      if (action === "search" && item.webSearch) return "web";
      return action === "create" || action === "delete" || action === "move" ? "edit" : action;
    }
  }
}

function actionCount(kind: Category, items: ItemLayout[], root?: string): number {
  if (kind !== "edit" && kind !== "read") return items.length;
  const files = new Set<string>();
  let unnamed = 0;
  for (const item of items) {
    const path = item.viewedImage || item.newPath || item.path || (item.target !== item.tool && item.target);
    if (path) files.add(relativePath(path, root));
    else unnamed++;
  }
  return files.size + unnamed;
}

function activeItem<T extends ItemLayout>(items: T[], approval?: ApprovalView, tail = false): T | undefined {
  const waiting = approval && items.find((item) => item.itemId === approval.itemId);
  const last = items.at(-1);
  return waiting ?? items.findLast(item => item.kind !== "plan" && isLive(item)) ??
    (tail && canKeepLive(last) ? last : undefined);
}

export function workedSummary(items: ItemLayout[], root?: string): string | undefined {
  const files = new Set<string>();
  let commands = 0;
  for (const item of items) {
    if (item.kind === "execCommand" && (item.status === "completed" || item.status === "failed")) commands++;
    if (item.kind !== "editDiff" || item.status !== "completed") continue;
    const path = item.newPath || item.path;
    if (path?.trim()) files.add(relativePath(path, root));
  }
  if (!files.size) return undefined;
  const [only] = files;
  const changed = files.size === 1 && only ? t("step.changedFile", { file: baseName(only) }) : tn("explore.edits", files.size);
  return commands ? joinParts([changed, tn("explore.commands", commands)]) : changed;
}

export function exploredSummary<T extends ItemLayout>(
  items: T[], detail: (item: T) => ItemView | undefined, approval?: ApprovalView, tail = false, open = false, root?: string,
): StepText {
  const active = activeItem(items, approval, tail);
  const waiting = approval !== undefined && active !== undefined && active.itemId === approval.itemId;

  const current = active && !open ? detail(active) : undefined;
  if (current) {
    const label = describeItem(current, waiting ? approval : undefined, false, tail, { root, names: traceNames(items, root) });
    return { ...label, expandable: true };
  }
  if (active && (waiting || isLive(active))) {
    return {
      verb: tn("explore.steps", items.length),
      trailer: waiting ? t("step.awaitingApproval") : t("explore.running", { count: items.filter(isLive).length }),
      trailerTone: waiting ? "warning" : "4",
      live: false,
      expandable: true,
    };
  }
  const tools = items.filter((item) => item.kind !== "thought");
  const groups = new Map<Category, ItemLayout[]>();
  for (const item of tools.length > 0 ? tools : items) {
    const key = category(item);
    const group = groups.get(key);
    if (group) group.push(item);
    else groups.set(key, [item]);
  }
  const ranked = [...groups.keys()].sort((a, b) => categories[a].priority - categories[b].priority);
  const shown = ranked.slice(0, 2);
  const parts: string[] = [];
  let hidden = 0;
  for (const [key, group] of groups) {
    if (shown.includes(key)) parts.push(categories[key].label(actionCount(key, group, root)));
    else hidden += group.length;
  }
  if (hidden > 0) parts.push(tn("explore.more", hidden));
  return { verb: joinParts(parts), live: false, expandable: true };
}
