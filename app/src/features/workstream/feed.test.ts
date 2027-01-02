import { expect, test } from "nsh/test";
import type { PostView } from "../../store/types";
import { feedRows, heldPosts, holdPosts, siteOf, spread } from "./feed";

const post = (postId: string, at: number, more: Partial<PostView> = {}): PostView => ({
  postId, threadId: "chat", kind: "update", title: postId, files: [], options: [], waits: false, answered: false, learning: false, opened: false, stepped: false, at, ...more,
});
const keys = (posts: PostView[]) => posts.map((entry) => entry.postId);
const outside = (postId: string, at: number) => post(postId, at, { publisher: { name: "owner", url: "https://github.com/owner" } });

test("no more than two posts from outside follow each other", () => {
  const posts = [outside("h", 8), outside("g", 7), outside("f", 6), outside("e", 5), post("d", 4), post("c", 3), outside("b", 2), post("a", 1)];
  expect(keys(spread(posts))).toEqual(["h", "g", "d", "f", "e", "c", "b", "a"]);
});

test("posts stay in order of time when nothing has to move", () => {
  const posts = [outside("e", 5), outside("d", 4), post("c", 3), outside("b", 2), post("a", 1)];
  expect(keys(spread(posts))).toEqual(["e", "d", "c", "b", "a"]);
  expect(keys(spread([outside("c", 3), outside("b", 2), outside("a", 1)]))).toEqual(["c", "b", "a"]);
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

test("the last visit is marked below every new post after posts moved", () => {
  const posts = spread([outside("d", 40), outside("c", 30), outside("b", 20), post("a", 10)]);
  expect(feedRows(posts, 25).map((row) => row.key)).toEqual(["d", "c", "seen", "a", "b"]);
  expect(feedRows(posts, 15).map((row) => row.key)).toEqual(["d", "c", "a", "b"]);
});

test("a site goes by its host", () => {
  expect(siteOf("https://www.example.com/news/1?from=feed")).toBe("example.com");
});
