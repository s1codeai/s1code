import { inBackground } from "../../shared/feedback";
import { isOnline } from "../../store/session";
import type { PostView, ThreadView } from "../../store/types";
import { markPostOpened } from "../../store/workstreams";
import { openLink } from "../thread/open";

export function markOpened(project: ThreadView, post: PostView) {
  if (!post.publisher || post.opened || !isOnline(project.envId)) return;
  inBackground("Failed to note that a post was opened", markPostOpened(project, post.postId));
}

export function openPostLink(project: ThreadView, post: PostView, url: string) {
  markOpened(project, post);
  openLink(url, undefined, project);
}
