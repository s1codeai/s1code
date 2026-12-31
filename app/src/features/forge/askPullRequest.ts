import { t } from "nsh/i18n";
import { askConfirm } from "../../shared/confirm";

const target = (number: number, title?: string | null) => ({
  icon: "pull-request" as const,
  name: [t("pr.number", { number }), title].filter(Boolean).join(" "),
});

export const askToClose = (number: number, title?: string | null) => askConfirm({
  title: t("review.closePullRequest"), target: target(number, title), body: t("review.closeHint"), action: t("review.close"),
});

export const askToMerge = (number: number, title: string, base?: string | null) => askConfirm({
  title: t("review.mergePullRequest"), target: target(number, title), body: base ? t("review.mergeHint", { base }) : t("review.mergeHintPlain"), action: t("pr.merge"),
});
