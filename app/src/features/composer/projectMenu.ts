import { t } from "nsh/i18n";
import { rowAge } from "../sidebar/view";
import { memberLine } from "../workstream/chatLine";
import { chatRows } from "../workstream/groups";
import { fileItem, memoryItem, postItem, postTitle, routineItem, taskItem, watchItem, type ProjectItemRecord } from "../workstream/items";
import { memoryLines } from "../workstream/memory";
import { scheduleText } from "../workstream/routine";
import { groupLabels } from "../workstream/tasks";
import { chatToken, talkStart, type TalkStart } from "../workstream/talk";
import { watchTitle } from "../workstream/watch";
import { membersOf } from "../workbench/AgentCrew";
import { parentOf } from "../workstream/files";
import { threadTitle } from "../../shared/names";
import type { MemoryEntryView, PostView, RoutineView, TaskRowView, ThreadView, WatchView, WorkstreamBookView, WorkstreamFileView } from "../../store/types";
import { rank, type ProjectPart, type Suggestion } from "./mentions";

export type ProjectMenu = { project: ThreadView; book: WorkstreamBookView };

const MOST = 40;

type Part = { label: () => string; hint: () => string; words: string; start?: TalkStart; startLabel?: () => string; items: (menu: ProjectMenu) => Suggestion[] };

function item(record: ProjectItemRecord, part: ProjectPart, id: string, label: string, detail: string): Suggestion {
  return { kind: "item", group: part, key: `${part}:${id}`, label, detail, token: "", record };
}

const parts: Record<ProjectPart, Part> = {
  task: {
    label: () => t("workstream.tab.tasks"), hint: () => t("talk.hint.task"), words: "task todo",
    items: ({ book }) => book.tasks.map((task: TaskRowView) =>
      item(taskItem(task), "task", task.taskId, task.title, groupLabels[task.group]())),
  },
  post: {
    label: () => t("workstream.tab.feed"), hint: () => t("talk.hint.post"), words: "feed post",
    items: ({ project, book }) => book.posts.map((post: PostView) =>
      item(postItem(project.threadId, post), "post", post.postId, postTitle(post), rowAge(post.at))),
  },
  chat: {
    label: () => t("workstream.tab.chats"), hint: () => t("talk.hint.chat"), words: "chat", start: "chat", startLabel: () => t("talk.new.chat"),
    items: ({ project }) => {
      const members = membersOf(project);
      return [...chatRows(members, "open"), ...chatRows(members, "done")].map(({ member }) => ({
        kind: "thread", group: "chat", key: `chat:${member.thread.threadId}`, label: threadTitle(member.thread), detail: memberLine(member), token: chatToken(member.thread),
      }));
    },
  },
  memory: {
    label: () => t("workstream.page.memory"), hint: () => t("talk.hint.memory"), words: "memory remember", start: "memory", startLabel: () => t("memory.new"),
    items: ({ book }) => memoryLines(book.entries, "all").map((entry: MemoryEntryView) =>
      item(memoryItem(entry), "memory", entry.text, entry.text, entry.topic ?? "")),
  },
  watch: {
    label: () => t("watch.title"), hint: () => t("talk.hint.watch"), words: "watch", start: "watch", startLabel: () => t("watch.new"),
    items: ({ book }) => book.watches.map((watch: WatchView) =>
      item(watchItem(watch), "watch", watch.watchId, watchTitle(watch), watch.enabled ? "" : t("routine.off"))),
  },
  routine: {
    label: () => t("workstream.routines"), hint: () => t("talk.hint.routine"), words: "routine schedule", start: "routine", startLabel: () => t("routine.new"),
    items: ({ book }) => book.routines.map((routine: RoutineView) =>
      item(routineItem(routine), "routine", routine.routineId, routine.name, routine.enabled ? scheduleText(routine.schedule) : t("routine.off"))),
  },
  shelf: {
    label: () => t("workstream.tab.files"), hint: () => t("talk.hint.shelf"), words: "library file",
    items: ({ book }) => book.files.filter((file) => !file.folder).sort((a, b) => b.modifiedAt - a.modifiedAt).map((file: WorkstreamFileView) => {
      const record = fileItem(file);
      return item(record, "shelf", file.path, record.label, parentOf(file.path));
    }),
  },
};

const order: ProjectPart[] = ["task", "post", "chat", "memory", "watch", "routine", "shelf"];
const named: Record<ProjectPart, number> = { task: 5, post: 4, chat: 5, shelf: 4, memory: 3, watch: 2, routine: 2 };
const mentioned: ProjectPart[] = ["task", "post", "chat", "shelf", "memory", "routine", "watch"];

const has = (entry: Suggestion, needle: string) => !needle || `${entry.label}\n${entry.detail}`.toLowerCase().includes(needle);
const clean = (query: string) => query.trim().toLowerCase();

const startRow = (part: ProjectPart, start: TalkStart, label: string): Suggestion =>
  ({ kind: "start", group: part, key: `start:${start}`, label, detail: "", token: "", text: talkStart(start) });

export function partSuggestions(menu: ProjectMenu, part: ProjectPart, query: string): Suggestion[] {
  const { start, startLabel, items } = parts[part];
  const needle = clean(query);
  const found = items(menu).filter((entry) => has(entry, needle)).slice(0, MOST);
  return start && startLabel && !needle ? [startRow(part, start, startLabel()), ...found] : found;
}

export function projectMentions(menu: ProjectMenu, query: string): Suggestion[] {
  const needle = clean(query);
  return mentioned.flatMap((part) => parts[part].items(menu).filter((entry) => has(entry, needle)).slice(0, named[part]));
}

export function projectParts(query: string): Suggestion[] {
  const needle = clean(query);
  const rows = order.map((part): Suggestion => ({ kind: "part", key: `part:${part}`, label: parts[part].label(), detail: parts[part].hint(), token: "", part }));
  const brief: Suggestion = { kind: "start", group: "brief", key: "start:brief", label: t("workstream.page.brief"), detail: t("talk.hint.brief"), token: "", text: talkStart("brief") };
  const words = (entry: Suggestion) => (entry.kind === "part" ? parts[entry.part].words : "instructions brief");
  return [...rows, brief].filter((entry) => !needle || rank(entry.label, `${words(entry)} ${entry.detail}`, needle) !== null);
}
