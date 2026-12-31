import { expect, test } from "nsh/test";
import type { PostView } from "../../store/types";
import { feedRows, filterPosts, heldPosts, holdPosts, linkNumber, sourceOf } from "./feed";

const post = (postId: string, at: number, more: Partial<PostView> = {}): PostView => ({
  postId, threadId: "chat", kind: "update", title: postId, files: [], options: [], waits: false, answered: false, learning: false, stepped: false, at, ...more,
});
const keys = (posts: PostView[]) => posts.map((entry) => entry.postId);
const source = { watchId: "w", name: "owner/peer" };

test("a post belongs to whoever sent it", () => {
  expect(sourceOf(post("a", 1), "project")).toBe("results");
  expect(sourceOf(post("a", 1, { threadId: "project" }), "project")).toBe("findings");
  expect(sourceOf(post("a", 1, { threadId: "project", source }), "project")).toBe("outside");
  expect(sourceOf(post("a", 1, { threadId: "project", basis: { kind: "lookAround" } }), "project")).toBe("outside");
});

test("a filter keeps the order of the feed", () => {
  const posts = [post("c", 3), post("b", 2, { threadId: "project" }), post("a", 1)];
  expect(keys(filterPosts(posts, "all", "project"))).toEqual(["c", "b", "a"]);
  expect(keys(filterPosts(posts, "results", "project"))).toEqual(["c", "a"]);
  expect(keys(filterPosts(posts, "outside", "project"))).toEqual([]);
});

test("the last visit is marked once, below the new posts", () => {
  const posts = [post("c", 30), post("b", 20), post("a", 10)];
  expect(feedRows(posts, 20).map((row) => row.key)).toEqual(["c", "seen", "b", "a"]);
  expect(feedRows(posts, 30).map((row) => row.key)).toEqual(["c", "b", "a"]);
  expect(feedRows(posts, 0).map((row) => row.key)).toEqual(["c", "b", "a"]);
});

test("new posts wait while the user reads, older pages do not", () => {
  const held = holdPosts([post("c", 30), post("b", 20)]);
  const { shown, hidden } = heldPosts([post("d", 40), post("c", 30), post("b", 20), post("a", 10)], held);
  expect(keys(shown)).toEqual(["c", "b", "a"]);
  expect(hidden).toBe(1);
  expect(heldPosts([post("d", 40)], null).hidden).toBe(0);
});

test("a held post shows its newest state", () => {
  const held = holdPosts([post("a", 10)]);
  expect(heldPosts([post("a", 10, { vote: "up" })], held).shown[0]?.vote).toBe("up");
});

test("a link to a pull request or an issue goes by its number", () => {
  expect(linkNumber("https://github.com/owner/peer/pull/12")).toBe("#12");
  expect(linkNumber("https://github.com/owner/peer/issues/7#comment")).toBe("#7");
  expect(linkNumber("https://github.com/owner/peer/releases/tag/v1")).toBeUndefined();
});
