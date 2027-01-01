import { t } from "nsh/i18n";
import { joinList, tn } from "../../i18n/format";
import type { MemoryEntryView, PostView, ProjectItemKind, RoutineView, SurroundingsView, TaskRowView, WatchView, WorkstreamFileView } from "../../store/types";
import { baseName } from "../thread/paths";
import { plainMarkdown } from "../thread/preview";
import { scheduleText } from "./routine";
import { watchTitle } from "./watch";

const LABEL = 60;

export type ProjectItemRecord = {
  kind: "project-item";
  version: 1;
  contextId: "";
  item: ProjectItemKind;
  label: string;
  id: string;
  threadId?: string;
  text: string;
};

function record(item: ProjectItemKind, name: string, id: string, text: string, threadId?: string): ProjectItemRecord {
  const line = name.replace(/\s+/g, " ").trim();
  const label = line.length > LABEL ? `${line.slice(0, LABEL).trimEnd()}…` : line;
  return { kind: "project-item", version: 1, contextId: "", item, label, id, text, ...(threadId ? { threadId } : {}) };
}

function aroundText({ named, found, waits }: SurroundingsView): string {
  const parts = [
    named.length ? tn("feed.around.named", named.length) : "",
    found.length ? tn("feed.around.found", found.length) : "",
    waits ? tn("feed.around.waits", waits) : "",
  ].filter(Boolean);
  return t("feed.around", { parts: joinList(parts) });
}

export const postTitle = (post: PostView) => post.around ? aroundText(post.around) : plainMarkdown(post.title);
export const postText = (post: PostView) => [postTitle(post), post.body].filter(Boolean).join("\n");

export const postItem = (project: string, post: PostView) =>
  record("post", postTitle(post), post.postId, postText(post), post.threadId === project ? undefined : post.threadId);
export const memoryItem = (entry: MemoryEntryView) => record("memory", entry.text, "", entry.text);
export const watchItem = (watch: WatchView) => record("watch", watchTitle(watch), watch.watchId, watchTitle(watch));
export const routineItem = (routine: RoutineView) =>
  record("routine", routine.name, routine.routineId, [routine.name, scheduleText(routine.schedule), routine.prompt].join("\n"));
export const taskItem = (task: TaskRowView, quote?: string | null) => record("task", task.title, task.taskId, quote ?? "");
export const fileItem = (file: WorkstreamFileView) => record("file", baseName(file.path), file.file, "");
