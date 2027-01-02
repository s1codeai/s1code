import type { PostView } from "../../store/types";

export type FeedRow = { kind: "post"; key: string; post: PostView } | { kind: "seen"; key: string };

const TOGETHER = 2;

export function spread(posts: PostView[]): PostView[] {
  const waiting = [...posts];
  const rows: PostView[] = [];
  let together = 0;
  while (waiting.length) {
    const own = together < TOGETHER ? 0 : waiting.findIndex((post) => !post.publisher);
    const [next] = waiting.splice(Math.max(0, own), 1);
    if (!next) break;
    together = next.publisher ? together + 1 : 0;
    rows.push(next);
  }
  return rows;
}

export function feedRows(posts: PostView[], seenAt: number): FeedRow[] {
  const rows: FeedRow[] = posts.map((post) => ({ kind: "post", key: post.postId, post }));
  const fresh = posts.findLastIndex((post) => post.at > seenAt) + 1;
  if (fresh > 0 && fresh < posts.length) rows.splice(fresh, 0, { kind: "seen", key: "seen" });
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

export const siteOf = (url: string) => /^https:\/\/(?:www\.)?([^/?#]+)/.exec(url)?.[1] ?? url;
