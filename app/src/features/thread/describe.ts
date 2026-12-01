import { t } from "nsh/i18n";
import { formatDuration, joinParts, slot, splitAtSlot, tn } from "../../i18n/format";
import type { ActionCode, ApprovalView, DelegationStatus, ItemView, SystemCode } from "../../store/client";
import { baseName } from "./paths";

export type TrailerTone = "4" | "warning" | "destructive";

export type StepText = {
  verb: string;
  object?: string;
  who?: string;
  trailer?: string;
  trailerTone?: TrailerTone;
  added?: number;
  removed?: number;
  live: boolean;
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
  agentExited: () => t("system.agentExited"),
  agentError: () => t("system.agentError"),
  agentAuthRequired: () => t("system.authRequired"),
};

function systemText(code: SystemCode | null | undefined): string {
  return code ? systemTexts[code]() : t("system.unknown");
}

const delegationTexts: Record<DelegationStatus, () => { text: string; tone: TrailerTone }> = {
  queued: () => ({ text: t("delegation.queued"), tone: "4" }),
  running: () => ({ text: t("delegation.running"), tone: "4" }),
  completed: () => ({ text: t("delegation.completed"), tone: "4" }),
  failed: () => ({ text: t("delegation.failed"), tone: "destructive" }),
  cancelled: () => ({ text: t("delegation.stopped"), tone: "destructive" }),
};

function searchTrailer(item: ItemView): string | undefined {
  if (item.matches == null) return undefined;
  if (item.files != null && item.files > 1) return t("step.matchesInFiles", { count: item.matches, files: item.files });
  if (item.files === 1) return tn("step.matchesInOneFile", item.matches);
  return tn("step.matches", item.matches);
}

export function planSummary(item: ItemView): string {
  const done = item.entries.filter((entry) => entry.status === "completed").length;
  return tn("step.planItems", item.entries.length, { done });
}

export function describeItem(item: ItemView, approval: ApprovalView | undefined): StepText {
  const live = item.status === "running" || (item.status === "pending" && !approval);
  switch (item.kind) {
    case "thought":
      return {
        verb: live ? t("step.thinking") : t("step.thought"),
        object: live ? undefined : item.durationMs != null && item.durationMs >= 1000 ? formatDuration(item.durationMs) : t("step.briefly"),
        live,
        expandable: item.text.length > 0,
      };
    case "plan":
      return { verb: t("step.plan"), object: planSummary(item), live: false, expandable: item.entries.length > 0 };
    case "system":
      return { verb: systemText(item.systemCode), live: false, expandable: false };
    case "readSearch": {
      const read = item.action === "read";
      return {
        verb: actionVerb(item.action, live),
        object: read ? baseName(item.target) : item.target,
        trailer: read ? (item.lines != null ? tn("step.lines", item.lines) : undefined) : searchTrailer(item),
        trailerTone: "4",
        live,
        expandable: item.preview.length > 0 || item.locations.length > 0,
      };
    }
    case "editDiff":
      return {
        verb: actionVerb(item.action, live),
        object: baseName(item.newPath ?? item.path),
        added: item.added,
        removed: item.action === "create" ? undefined : item.removed,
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
          trailerTone: "4",
          live: false,
          expandable: false,
        };
      }
      const failed = item.status === "failed" || (item.exitCode != null && item.exitCode !== 0);
      const cancelled = item.status === "cancelled";
      return {
        verb: cancelled ? t("step.stopped") : actionVerb("execute", live),
        object: item.command,
        trailer: failed
          ? item.exitCode != null
            ? t("step.exitCode", { code: item.exitCode })
            : t("step.failed")
          : item.durationMs != null && !live
            ? formatDuration(item.durationMs)
            : undefined,
        trailerTone: failed ? "destructive" : "4",
        live,
        expandable: true,
      };
    }
    case "delegation": {
      const status = delegationTexts[item.taskStatus ?? "queued"]();
      return {
        verb: actionVerb("delegate", false),
        who: item.agentId,
        object: item.target,
        trailer: status.text,
        trailerTone: status.tone,
        live: item.taskStatus === "running",
        expandable: item.conclusion != null || item.childThreadId != null,
      };
    }
    default:
      return { verb: actionVerb(item.action, live), object: item.target, live, expandable: false };
  }
}

export function exploredSummary(items: ItemView[]): StepText {
  const files = new Set(items.filter((i) => i.kind === "readSearch" && i.action === "read").map((i) => i.target)).size;
  const searches = items.filter((i) => i.kind === "readSearch" && i.action !== "read").length;
  const pages = items.filter((i) => i.kind === "generic").length;
  const parts: string[] = [];
  if (files > 0) parts.push(tn("explore.files", files));
  if (searches > 0) parts.push(tn("explore.searches", searches));
  if (pages > 0) parts.push(tn("explore.pages", pages));
  const live = items.some((i) => i.status === "running" || i.status === "pending");
  return { verb: live ? t("step.exploring") : t("step.explored"), object: joinParts(parts), live, expandable: true };
}
