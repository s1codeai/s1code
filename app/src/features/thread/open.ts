import { openThread } from "../../store/client";
import { threadTarget } from "./links";

export function openLink(url: string) {
  const target = threadTarget(url);
  if (target) openThread(target.threadId, target.envId);
}
