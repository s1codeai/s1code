import { t } from "nsh/i18n";
import { joinDots, joinList } from "../../i18n/format";
import { threadModelLabel } from "../../shared/models";
import { threadTitle } from "../../shared/names";
import { threadOf } from "../../store/session";
import type { ChatOutcomeView, ThreadView } from "../../store/types";
import { approvalSubject } from "../composer/approvalText";
import { resultPreview } from "../thread/preview";
import { statusOf } from "../workbench/AgentCrew";
import type { CrewMember } from "../workbench/crew";
import { openPullRequestOf } from "./groups";

export type ChatLine = { text: string; tone: "warning" | "3"; live: boolean; pressing: boolean };

const quiet = (text: string): ChatLine => ({ text, tone: "3", live: false, pressing: false });

export function outcomeLine(outcome: ChatOutcomeView | undefined): ChatLine {
  return quiet(resultPreview(outcome?.text ?? "").text);
}

export function waitsFor(thread: ThreadView): string {
  const before = (thread.projectChat?.after ?? []).flatMap((id) => threadOf(id, thread.envId) ?? []);
  return before.length > 0 ? t("workstream.chat.after", { chats: joinList(before.map(threadTitle)) }) : t("workstream.awaitingSlot");
}

export function chatLine(member: CrewMember, askedHere = false): ChatLine {
  const { thread } = member;
  if (askedHere && member.requests > 0) return { text: statusOf(member), tone: "warning", live: false, pressing: true };
  if (member.approval) return { text: approvalSubject(member.approval), tone: "warning", live: false, pressing: true };
  if (member.requests > 0) return { text: thread.pendingQuestionPreview?.trim() || statusOf(member), tone: "warning", live: false, pressing: true };
  if (thread.awaitingSlot) return { ...quiet(waitsFor(thread)), pressing: true };
  if (member.state === "failed" || member.state === "interrupted" || member.state === "stopped") return { ...quiet(statusOf(member)), pressing: true };
  if (thread.busy && thread.projectChat?.quiet) return { ...quiet(t("workstream.chat.quiet")), pressing: true };
  if (thread.busy && thread.pullRequests.some((pr) => pr.repairs > 0)) return { ...quiet(t("workstream.chat.repairing")), live: true, pressing: true };
  if (thread.busy) return { ...quiet(member.progress || threadModelLabel(thread)), live: true };
  return quiet(resultPreview(thread.projectChat?.result ?? thread.delegationResult?.preview ?? "").text);
}

export function memberLine(member: CrewMember): string {
  const pr = openPullRequestOf(member.thread);
  const { text } = chatLine(member);
  return joinDots([pr ? t("pr.number", { number: pr.number }) : "", text || threadModelLabel(member.thread)].filter(Boolean));
}
