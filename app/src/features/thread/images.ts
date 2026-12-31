import { computed } from "nsh";
import { desktopText } from "../../i18n/locale";
import { isPicture } from "../../lib/pictures";
import { copyText } from "../../shared/feedback";
import { assetResource, fileKey, fileKind, type WorkspaceSubject } from "../../store/assets";
import { absolutePath, threadOf } from "../../store/session";
import type { MarkdownImageResolver } from "../../ui/Markdown";
import type { ResultProps } from "../../ui/Result";
import { MAX_IMAGE_BYTES } from "../composer/quotedFile";
import { hasFileManager, openInEditor } from "../workbench/editors";
import { downloadFile } from "./openFile";
import { imageSource } from "./paths";

export function imagePlace({ envId, threadId, path }: Omit<WorkspaceSubject, "kind">): Pick<ResultProps, "copyPath" | "reveal"> {
  const thread = threadId ? threadOf(threadId, envId) : undefined;
  return {
    copyPath: () => copyText(absolutePath(thread, path), "path"),
    reveal: thread && hasFileManager(thread)
      ? { label: desktopText("files.revealInFinder"), run: () => openInEditor(thread, "finder", path) }
      : undefined,
  };
}

export function threadImageResolver(envId: string | null | undefined, threadId: string | null | undefined, base?: string, revision?: string): MarkdownImageResolver {
  return (src) => {
    const source = computed(() => imageSource(src(), base));
    const subject = computed<WorkspaceSubject | null>(() => {
      const value = source();
      if (!envId || !threadId || !value || !("path" in value)) return null;
      const file = { kind: "workspace" as const, envId, threadId, path: value.path };
      return fileKind(file) === "image" ? file : null;
    });
    const asset = assetResource(subject);
    const url = () => {
      const value = source();
      if (value && "url" in value) return value.url;
      if (!subject()) return null;
      const current = asset.value();
      if (current === undefined) return asset.offline() ? null : undefined;
      return current?.kind === "image" ? current.url : null;
    };
    const place = () => {
      const current = subject();
      return current ? imagePlace(current) : undefined;
    };
    const materialize = async () => {
      const current = asset.value();
      if (!current || current.kind !== "image" || current.sizeBytes > MAX_IMAGE_BYTES) throw new Error("Image unavailable");
      const response = await fetch(current.url, { headers: { Range: `bytes=0-${MAX_IMAGE_BYTES - 1}` } });
      if (!response.ok || Number(response.headers.get("content-length")) !== current.sizeBytes) throw new Error("Image unavailable");
      const bytes = Buffer.from(await response.arrayBuffer());
      return `data:${current.mimeType};base64,${bytes.toString("base64")}`;
    };
    return {
      key: () => {
        const current = subject();
        return current ? JSON.stringify([fileKey(current), revision]) : null;
      },
      src: url,
      get download() {
        const current = subject();
        return current ? () => void downloadFile(current) : undefined;
      },
      get materialize() { return isPicture(asset.value()?.mimeType) ? materialize : undefined; },
      get copyPath() { return place()?.copyPath; },
      get reveal() { return place()?.reveal; },
    };
  };
}
