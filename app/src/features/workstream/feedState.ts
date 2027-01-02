import { computed, signal, untracked, type Accessor, type ScrollEvent, type ScrollRef } from "nsh";
import { task, watch } from "../../lib/reactive";
import { windowFocused } from "../../lib/windowFocus";
import { inBackground } from "../../shared/feedback";
import { projectFilter } from "../../shared/projectPanel";
import { approvalsFor } from "../../store/session";
import type { PostView, ThreadView, WorkstreamBookView } from "../../store/types";
import { seeFeed, showMorePosts } from "../../store/workstreams";
import { distanceToEnd } from "../thread/reading";
import { asksInChat } from "./asks";
import { feedRows, filterPosts, heldPosts, holdPosts, type Held } from "./feed";

const TOP = 24;
const AHEAD = 600;

const projectWaits = (project: ThreadView) =>
  !asksInChat(project) && ((project.workstream?.asking.length ?? 0) > 0 || approvalsFor(project.threadId, project.envId).length > 0);

export function news(project: ThreadView): string | undefined {
  if (projectWaits(project)) return "bg-warning";
  return (project.workstream?.unread ?? 0) > 0 ? "bg-focus" : undefined;
}

const newest = (posts: PostView[]) => posts.reduce((at, post) => Math.max(at, post.at), 0);

export function createFeed(project: () => ThreadView, book: Accessor<WorkstreamBookView>, shown: Accessor<boolean>) {
  const top = signal(true);
  const held = signal<Held | null>(null);
  const since = signal(0);
  let scroll: ScrollRef | undefined;
  let caughtUp = false;
  const filter = computed(() => projectFilter(project(), "feed"));
  const chosen = computed(() => filterPosts(book().posts, filter(), project().threadId));
  const view = computed(() => heldPosts(chosen(), held()));
  const rows = computed(() => feedRows(view().shown, since()));
  const hold = () => {
    if (!untracked(held)) held.set(holdPosts(untracked(chosen)));
  };
  const release = () => held.set(null);
  watch(filter, () => {
    release();
    if (!untracked(top)) scroll?.scrollTo({ y: 0, animated: false });
  });
  const older = task(async () => { await showMorePosts(project()); });
  watch(() => top() && view().hidden > 0, (stale) => { if (stale) release(); });
  const reads = computed(() => book().feedLoaded && windowFocused() && shown());
  watch(reads, (reading) => {
    if (!reading) return;
    const { seenAt, posts } = untracked(book);
    since.set(seenAt);
    caughtUp = newest(posts) <= seenAt;
  });
  watch(() => reads() && top() ? newest(book().posts) : 0, (at) => {
    if (at <= untracked(book).seenAt) return;
    if (caughtUp) since.set(at);
    inBackground("Failed to mark the project feed as seen", seeFeed(untracked(project), at));
  });
  const files = computed(() => new Map(book().files.map((file) => [file.path, file])));
  return {
    rows,
    file: (path: string) => files().get(path),
    hidden: () => view().hidden,
    readingOlder: () => older.busy(),
    hold,
    ref: (target: ScrollRef) => { scroll = target; },
    scrolled: (event: ScrollEvent) => {
      if (event.offset.y > TOP) hold();
      top.set(event.offset.y <= TOP);
      if (book().more && distanceToEnd(event) < AHEAD && !older.busy()) void older();
    },
    showNew: () => {
      release();
      scroll?.scrollTo({ y: 0, animated: true });
    },
  };
}

export type FeedState = ReturnType<typeof createFeed>;
