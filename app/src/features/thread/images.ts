import { chatImage } from "../../store/images";
import type { MarkdownImageResolver } from "../../ui/Markdown";
import { imageSource } from "./paths";

export function threadImageResolver(envId: string | null | undefined, threadId: string | null | undefined, base?: string, revision?: string): MarkdownImageResolver {
  return (src) => chatImage(() => {
    const source = imageSource(src(), base);
    if (!source) return null;
    if ("url" in source) return source.url;
    return envId && threadId ? { kind: "workspace", envId, threadId, path: source.path, revision } : null;
  });
}
