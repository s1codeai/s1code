import type { FeedFilter } from "../../shared/projectPanel";
import type { PostView } from "../../store/types";

export type FeedRow = { kind: "post"; key: string; post: PostView } | { kind: "seen"; key: string };

export function sourceOf(post: Pick<PostView, "source" | "basis" | "threadId">, project: string): Exclude<FeedFilter, "all"> {
  if (post.source || post.basis?.kind === "lookAround") return "outside";
  return post.threadId === project ? "findings" : "results";
}

export const filterPosts = (posts: PostView[], filter: FeedFilter, project: string) =>
  filter === "all" ? posts : posts.filter((post) => sourceOf(post, project) === filter);

export function feedRows(posts: PostView[], seenAt: number): FeedRow[] {
  const rows: FeedRow[] = [];
  let fresh = false;
  let marked = false;
  for (const post of posts) {
    if (fresh && !marked && post.at <= seenAt) {
      rows.push({ kind: "seen", key: "seen" });
      marked = true;
    }
    fresh ||= post.at > seenAt;
    rows.push({ kind: "post", key: post.postId, post });
  }
  return rows;
}

export type Held = { order: readonly string[]; oldest: number };

export const holdPosts = (posts: PostView[]): Held => ({
  order: posts.map((post) => post.postId),
  oldest: posts.reduce((at, post) => Math.min(at, post.at), Infinity),
});

export function heldPosts(posts: PostView[], held: Held | null): { shown: PostView[]; hidden: number } {
  if (!held) return { shown: posts, hidden: 0 };
  const byId = new Map(posts.map((post) => [post.postId, post]));
  const kept = held.order.flatMap((id) => byId.get(id) ?? []);
  const known = new Set(held.order);
  const others = posts.filter((post) => !known.has(post.postId));
  const older = others.filter((post) => post.at <= held.oldest);
  return { shown: [...kept, ...older], hidden: others.length - older.length };
}

const REPOSITORY = /^https:\/\/github\.com\/[^/]+\/[^/]+\/(?:pull|issues)\/(\d+)/;

export const linkNumber = (url: string): string | undefined => {
  const number = REPOSITORY.exec(url)?.[1];
  return number && `#${number}`;
};

export const shortName = (repository: string) => repository.split("/").at(-1) || repository;
