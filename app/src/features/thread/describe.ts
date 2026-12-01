import { t } from "nsh/i18n";
import { formatDuration, joinParts, tn } from "../../i18n/format";
import { threads, type ApprovalView, type ItemView } from "../../store/client";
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

function actionVerb(action: string, live: boolean): string {
  switch (action) {
    case "read":
      return live ? t("step.reading") : t("step.read");
    case "search":
      return live ? t("step.searching") : t("step.searched");
    case "list":
      return live ? t("step.listing") : t("step.listed");
    case "edit":
      return live ? t("step.editing") : t("step.edited");
    case "create":
      return live ? t("step.creating") : t("step.created");
    case "delete":
      return live ? t("step.deleting") : t("step.deleted");
    case "move":
      return live ? t("step.moving") : t("step.moved");
    case "execute":
      return live ? t("step.running") : t("step.ran");
    case "delegate":
      return live ? t("step.delegating") : t("step.delegated");
    case "fetch":
      return live ? t("step.fetching") : t("step.fetched");
    default:
      return live ? t("step.calling") : t("step.called");
  }
}

function systemText(code: string): string {
  switch (code) {
    case "interrupted":
      return t("system.interrupted");
    case "agent_exited":
      return t("system.agentExited");
    case "agent_error":
      return t("system.agentError");
    case "agent_auth_required":
      return t("system.authRequired");
    case "permission_expired":
      return t("system.permissionExpired");
    case "permission_denied":
      return t("system.permissionDenied");
    case "turn_cancelled":
      return t("system.turnCancelled");
    case "waiting_children":
      return t("system.waitingChildren");
    case "children_received":
      return t("system.childrenReceived");
    default:
      return t("system.unknown");
  }
}

function childStatus(item: ItemView): string {
  const child = item.childThreadId ? threads().find((thread) => thread.threadId === item.childThreadId) : undefined;
  switch (child?.status) {
    case "running":
      return "running";
    case "waiting_approval":
      return "waiting";
    case "completed":
    case "failed":
    case "cancelled":
    case "interrupted":
      return child.status;
    default:
      return item.taskStatus;
  }
}

function firstLine(text: string): string {
  return text.split("\n").find((line) => line.trim().length > 0)?.trim() ?? "";
}

function delegationStatus(status: string): { text: string; tone: TrailerTone } {
  switch (status) {
    case "queued":
      return { text: t("delegation.queued"), tone: "4" };
    case "starting":
      return { text: t("delegation.starting"), tone: "4" };
    case "running":
      return { text: t("delegation.running"), tone: "4" };
    case "waiting":
      return { text: t("delegation.waiting"), tone: "4" };
    case "interrupted":
      return { text: t("delegation.interrupted"), tone: "destructive" };
    case "completed":
      return { text: t("delegation.completed"), tone: "4" };
    case "failed":
      return { text: t("delegation.failed"), tone: "destructive" };
    default:
      return { text: t("delegation.stopped"), tone: "destructive" };
  }
}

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
        object: item.durationMs != null ? formatDuration(item.durationMs) : undefined,
        live,
        expandable: item.text.length > 0,
      };
    case "plan":
      return { verb: t("step.plan"), object: planSummary(item), live: false, expandable: item.entries.length > 0 };
    case "system":
      return { verb: systemText(item.code), live: false, expandable: false };
    case "read_search": {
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
    case "edit_diff":
      return {
        verb: actionVerb(item.action, live),
        object: baseName(item.newPath ?? item.path),
        added: item.added,
        removed: item.action === "create" ? undefined : item.removed,
        live,
        expandable: item.hunks.length > 0,
      };
    case "exec_command": {
      if (approval) {
        return {
          verb: t("step.waiting"),
          object: t("step.waitApproval", { command: item.command }),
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
    case "question": {
      const dismissed = item.status === "cancelled" || item.status === "failed";
      return {
        verb: live ? t("step.asking") : t("step.asked"),
        object: item.questions[0]?.question ?? "",
        trailer: dismissed ? t("question.dismissed") : undefined,
        trailerTone: "4",
        live,
        expandable: item.answers.length > 0,
      };
    }
    case "user_msg":
      return { verb: t("step.delegationResult"), object: firstLine(item.text), live: false, expandable: item.text.length > 0 };
    case "delegation": {
      const live = childStatus(item);
      const status = delegationStatus(live);
      return {
        verb: actionVerb("delegate", false),
        who: item.agentId,
        object: item.target,
        trailer: status.text,
        trailerTone: status.tone,
        live: live === "running" || live === "starting",
        expandable: item.conclusion != null || item.childThreadId != null,
      };
    }
    default:
      return { verb: actionVerb(item.action, live), object: item.target, live, expandable: false };
  }
}

export function exploredSummary(items: ItemView[]): StepText {
  const files = new Set(items.filter((i) => i.kind === "read_search" && i.action === "read").map((i) => i.target)).size;
  const searches = items.filter((i) => i.kind === "read_search" && i.action !== "read").length;
  const pages = items.filter((i) => i.kind === "generic").length;
  const parts: string[] = [];
  if (files > 0) parts.push(tn("explore.files", files));
  if (searches > 0) parts.push(tn("explore.searches", searches));
  if (pages > 0) parts.push(tn("explore.pages", pages));
  const live = items.some((i) => i.status === "running" || i.status === "pending");
  return { verb: live ? t("step.exploring") : t("step.explored"), object: joinParts(parts), live, expandable: true };
}
