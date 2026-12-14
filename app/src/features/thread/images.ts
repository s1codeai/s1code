import { isOnline } from "../../store/session";
import { workspaceImageRead } from "../../store/threads";
import type { MarkdownImageResolver } from "../../ui/Markdown";
import { imageSource } from "./paths";

export function threadImageResolver(envId: string | null | undefined, threadId: string | null | undefined, base?: string): MarkdownImageResolver {
  const online = !!envId && !!threadId && isOnline(envId);
  return (src) => {
    const source = imageSource(src, base);
    if (!source) return null;
    if ("url" in source) return source.url;
    if (!online || !envId || !threadId) return null;
    return workspaceImageRead(envId, threadId, source.path).then((found) => found ?? null, () => null);
  };
}
