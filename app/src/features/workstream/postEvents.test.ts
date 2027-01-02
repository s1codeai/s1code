import { afterEach, expect, test } from "nsh/test";
import { setLocale } from "nsh/i18n";
import type { PostEventView, PostView } from "../../store/types";
import { postTitle, shownPost } from "./items";

const told = (event: Partial<PostEventView> & Pick<PostEventView, "kind">, body?: string): PostView => ({
  postId: "a", threadId: "chat", kind: "update", title: "What the chat wrote", body, files: [], options: [], waits: false, answered: false, learning: false,
  opened: false, stepped: false, at: 1, event: { name: "", number: 0, ...event },
});

afterEach(() => setLocale("en"));

test("an event is told in the language of the app", () => {
  const events = [
    told({ kind: "pull", phase: "failing", number: 7 }),
    told({ kind: "checks", name: "CI", place: "main" }),
    told({ kind: "stuck", name: "Faster start", trouble: "silent" }),
    told({ kind: "fixed", place: "acme/widgets#4", version: "1.2.0" }),
    told({ kind: "packages", name: "tokio", version: "2.0.0", number: 3 }),
  ];
  expect(events.map(postTitle)).toEqual([
    "Checks fail on pull request #7", "CI fails on main", "“Faster start” is stuck", "acme/widgets#4 is fixed in 1.2.0", "tokio 2.0.0 and 3 more updates are out",
  ]);
  setLocale("zh-CN");
  expect(events.map(postTitle)).toEqual([
    "PR #7 的检查没过", "main 上的 CI 没过", "「Faster start」卡住了", "acme/widgets#4 在 1.2.0 里修好了", "tokio 出了 2.0.0，还有 3 个依赖有新版",
  ]);
});

test("a pull request the chat wrote about keeps the chat’s words", () => {
  expect(postTitle(told({ kind: "pull", number: 7 }))).toBe("What the chat wrote");
});

test("a stuck task says why, and drops the reason once it goes on", () => {
  const post = told({ kind: "stuck", taskId: "tsk_1", name: "Faster start", trouble: "needs" }, "A key for the host");
  expect(shownPost(post, () => true)).toEqual({ title: "“Faster start” is stuck", body: "It can’t go on without something\nA key for the host" });
  expect(shownPost(post, () => false)).toEqual({ title: "“Faster start” is no longer stuck", body: "" });
});
