import { expect, test } from "nsh/test";
import type { PostView, ThreadView, WorkstreamBookView } from "../../store/types";
import { partSuggestions, projectMentions, projectParts, type ProjectMenu } from "./projectMenu";

const post = (postId: string, title: string, threadId: string): PostView =>
  ({ postId, threadId, kind: "update", title, files: [], options: [], waits: false, answered: false, learning: false, opened: false, stepped: false, at: 1 });

const book = {
  tasks: [{ taskId: "t1", title: "Startup reads the cache once", group: "idea" }],
  posts: [post("p1", "Startup takes 250 ms", "lead"), post("p2", "Build output is smaller", "chat")],
  entries: [{ text: "We ship on Tuesdays", by: "you", day: "2026-12-30", told: false, evidence: [] }],
  watches: [],
  routines: [{ routineId: "r1", name: "Measure startup", prompt: "Measure ten times", schedule: { time: "09:00", weekdays: [] }, enabled: true, quiet: true, runs: [] }],
  files: [{ path: "reports/Startup.html", file: "/home/reports/Startup.html", folder: false, pinned: false, mimeType: "text/html", sizeBytes: 1, modifiedAt: 1, byUser: false }],
} as unknown as WorkstreamBookView;
const menu: ProjectMenu = { project: { threadId: "lead", envId: "nowhere" } as ThreadView, book };
const keys = (rows: { key: string }[]) => rows.map((row) => row.key);

test("a project lists its own things first and narrows them by name", () => {
  expect(keys(projectParts(""))).toEqual(["part:task", "part:post", "part:chat", "part:memory", "part:watch", "part:routine", "part:shelf", "start:brief"]);
  expect(keys(projectParts("mem"))[0]).toBe("part:memory");
  expect(projectParts("zzzz")).toEqual([]);
});

test("a part starts with a new one, and a query leaves only what matches", () => {
  expect(keys(partSuggestions(menu, "memory", ""))).toEqual(["start:memory", "memory:We ship on Tuesdays"]);
  expect(keys(partSuggestions(menu, "memory", "tuesday"))).toEqual(["memory:We ship on Tuesdays"]);
  expect(keys(partSuggestions(menu, "post", ""))).toEqual(["post:p1", "post:p2"]);
});

test("one query finds the tasks, posts, files and routines of a project", () => {
  expect(keys(projectMentions(menu, "startup"))).toEqual(["task:t1", "post:p1", "shelf:reports/Startup.html", "routine:r1"]);
});

test("a post carries its words and the chat that sent it", () => {
  const [own, sent] = partSuggestions(menu, "post", "");
  expect(own).toMatchObject({ kind: "item", record: { item: "post", id: "p1", text: "Startup takes 250 ms" } });
  expect(own?.kind === "item" && own.record.threadId).toBeUndefined();
  expect(sent).toMatchObject({ record: { id: "p2", threadId: "chat" } });
});
