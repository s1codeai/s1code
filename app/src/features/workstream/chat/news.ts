import { t } from "nsh/i18n";
import type { ItemView, TaskNewsKind, TaskNewsView } from "../../../store/types";
import { troubleText } from "../tasks";

const indented = (text: string) => text.trim().replaceAll("\n", "\n  ");

const quoted = (text: string) => `> ${text.trim().replaceAll("\n", "\n> ")}`;

function yours({ yours: checks }: TaskNewsView): string {
  if (!checks.length) return "";
  const lines = checks.map(({ text, proof }) => (proof ? `- ${text}\n  ${indented(proof)}` : `- ${text}`));
  return `${t("task.news.look")}\n${lines.join("\n")}`;
}

function nextStep(news: TaskNewsView): string {
  if (news.pullRequests.length) return t("task.news.mergePull", { pull: news.pullRequests.join(" ") });
  return news.merges ? t("task.news.mergeHere") : t("task.news.accept");
}

const told: Record<TaskNewsKind, (news: TaskNewsView) => string[]> = {
  yours: (news) => [t("task.news.ready", { task: news.title, summary: news.summary ?? "" }).trim(), yours(news), ...news.files, nextStep(news)],
  stuck: (news) => [
    news.stuck ? t("task.news.stuck", { task: news.title, reason: troubleText(news.stuck.trouble) }) : news.title,
    news.stuck?.text ? quoted(news.stuck.text) : "",
    t("task.news.stuckNext"),
  ],
  merged: (news) => [t("task.news.merged", { task: news.title, summary: news.summary ?? "", pull: news.pullRequests.join(" ") }).trim()],
};

const newsText = (news: TaskNewsView[]) => news.flatMap((entry) => told[entry.kind](entry)).filter(Boolean).join("\n\n");

export const spokenText = (item: ItemView | undefined) => (item?.taskNews.length ? newsText(item.taskNews) : item?.text ?? "");
