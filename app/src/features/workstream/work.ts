import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { effortLabel } from "../../shared/models";
import type { ThreadView, WorkReason, WorkRow } from "../../store/types";

const titles: Record<WorkRow, () => string> = {
  light: () => t("work.light"),
  standard: () => t("work.standard"),
  heavy: () => t("work.heavy"),
  review: () => t("work.review"),
  stronger: () => t("work.stronger"),
};

const hints: Record<WorkRow, () => string> = {
  light: () => t("work.lightHint"),
  standard: () => t("work.standardHint"),
  heavy: () => t("work.heavyHint"),
  review: () => t("work.reviewHint"),
  stronger: () => t("work.strongerHint"),
};

const reasons: Record<WorkReason, () => string> = {
  named: () => t("work.reason.named"),
  projectRow: () => t("work.reason.projectRow"),
  projectModel: () => t("work.reason.projectModel"),
  machineRow: () => t("work.reason.machineRow"),
  mainModel: () => t("work.reason.mainModel"),
  otherVendor: () => t("work.reason.otherVendor"),
  quota: () => t("work.reason.quota"),
  raised: () => t("work.reason.raised"),
};

const defaults: Record<WorkRow, () => string> = {
  light: () => t("work.mainAt", { effort: effortLabel("medium") }),
  standard: () => t("work.mainAt", { effort: effortLabel("high") }),
  heavy: () => t("work.mainAt", { effort: effortLabel("xhigh") }),
  review: () => t("work.otherVendorAt", { effort: effortLabel("high") }),
  stronger: () => t("work.notSet"),
};

export const workRows = ["light", "standard", "heavy", "review", "stronger"] as const satisfies readonly WorkRow[];

export const workTitle = (row: WorkRow) => titles[row]();
export const workHint = (row: WorkRow) => hints[row]();
export const workDefault = (row: WorkRow) => defaults[row]();

export function workText(chat: ThreadView): string | undefined {
  const work = chat.projectChat?.work ?? undefined;
  return work && joinParts([workTitle(work.row), reasons[work.reason]()]);
}
