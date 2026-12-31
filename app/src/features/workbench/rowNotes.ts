import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { detailsRowVisible } from "../../shared/layout";
import { isOnline } from "../../store/session";
import type { PullRequestView } from "../../store/types";
import type { Tone } from "../../ui/styles";
import { mergeStopLabel } from "../forge/PullRequestActions";
import { prState } from "../thread/PullRequests";
import { changeLines } from "./ChangesSummary";
import type { FailedAction } from "./gitFlow";
import type { PullLead } from "./nextStep";
import { pullRequestWord } from "./pullRequestStatus";
import type { ToolsState } from "./toolParts";

export type RowNote = { text: string; tone: Tone; detail?: string };

const failures: Record<FailedAction, () => string> = {
  commit: () => t("tools.failure.commit"),
  push: () => t("tools.failure.push"),
  createPr: () => t("tools.failure.createPr"),
  pull: () => t("tools.failure.pull"),
};

export function pullRowNote(pr: PullRequestView, lead: PullLead | undefined): RowNote {
  const action = lead?.step.decisions.action;
  const state = action?.state();
  if (state === "failed") {
    return { text: lead?.step.kind() === "merge" ? t("tools.failure.merge") : t("tools.failure.action"), tone: "destructive", detail: action?.text() };
  }
  if (state === "verify") return { text: t("pr.resultUnknown"), tone: "warning" };
  if (state === "changed") return { text: t("tools.pr.changed"), tone: "warning", detail: action?.text() };
  const current = lead?.step.current() ?? pr;
  if (current.state !== "open") return { text: prState(current), tone: "3" };
  const stopped = pr.mergeWait?.stopped;
  if (stopped) return { text: t("tools.pr.autoOff"), tone: "warning", detail: mergeStopLabel[stopped]() };
  if (lead ? lead.step.decisions.automatic() : pr.mergeWait) return { text: t("tools.pr.autoOn"), tone: "3" };
  return current.isDraft ? { text: prState(current), tone: "3" } : pullRequestWord(current);
}

export function changesRowNote(state: ToolsState): RowNote | undefined {
  if (!detailsRowVisible("git") || !isOnline(state.thread.envId)) return undefined;
  const { git } = state.git;
  const failed = git.failedAction();
  if (failed && !git.runningAction()) return { text: failures[failed](), tone: "destructive", detail: git.failure() };
  const choice = git.choice();
  if (choice === "conflicts") return { text: t("tools.pr.conflicts"), tone: "destructive" };
  const lines = changeLines(state.thread);
  if (lines && lines.insertions + lines.deletions > 0) return undefined;
  const status = state.thread.gitStatus;
  if (choice === "diverged") return { text: t("tools.changes.diverged"), tone: "warning" };
  if (choice === "pull" && status?.behind) return { text: tn("pull.behind", status.behind), tone: "3" };
  if (status?.ahead && status.dirtyFiles === 0 && git.canPrimary()) return { text: t("tools.changes.toPush", { count: status.ahead }), tone: "3" };
  return undefined;
}
