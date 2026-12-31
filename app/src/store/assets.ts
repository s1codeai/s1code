import { computed, platform, resource } from "nsh";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { hasPermission, isOnline, LOCAL, rootOf, threadOf } from "./session";
import type { ActionResult, AssetAction, AssetInput, AssetView, AttachmentView, PreviewKind } from "./types";
import { webAsset } from "./webAssets";
import { isUploading, watchUploads } from "./uploads";

export type AttachmentSubject = { kind: "attachment"; envId: string; threadId: string | null; attachment: AttachmentView };
export type WorkspaceSubject = { kind: "workspace"; envId: string; threadId: string | null; path: string; line?: number };
export type FileSubject = AttachmentSubject | WorkspaceSubject;

export function attachmentKind(file: AttachmentView): PreviewKind {
  return Client.previewKind(file.name, file.mimeType);
}

export function fileKind(subject: FileSubject): PreviewKind {
  return subject.kind === "attachment" ? attachmentKind(subject.attachment) : Client.previewKind(subject.path, null);
}

export const filePath = (subject: FileSubject) => subject.kind === "attachment" ? subject.attachment.name : subject.path;

export function fileKey(subject: FileSubject) {
  const { envId, threadId, kind } = subject;
  if (kind === "attachment") return JSON.stringify([envId, threadId, kind, subject.attachment.id]);
  const thread = threadId && threadOf(threadId, envId);
  return JSON.stringify([envId, threadId, kind, subject.path, thread && rootOf(thread), thread && thread.gitStatus?.headSha]);
}

function input(subject: FileSubject): AssetInput {
  const { envId, threadId } = subject;
  return subject.kind === "attachment"
    ? { envId, threadId, attachment: subject.attachment }
    : { envId, threadId, path: subject.path };
}

const previewAllowed = (envId: string) => envId === LOCAL || hasPermission(envId, "previewForward");

async function mint(subject: FileSubject, download: boolean, refresh: boolean) {
  if (!previewAllowed(subject.envId)) return null;
  const asset = await Client.assetUrl(input(subject), download ? "download" : "view", refresh);
  return asset && platform.os === "web" && subject.envId !== LOCAL ? webAsset(subject.envId, asset) : asset;
}

export function assetResource(source: () => FileSubject | null) {
  const subject = computed(source);
  const env = computed(() => subject()?.envId);
  const id = computed(() => {
    const current = subject();
    return current?.kind === "attachment" ? current.attachment.id : null;
  });
  const uploads = watchUploads(() => {
    const attachment = id();
    return attachment ? [attachment] : [];
  });
  const key = computed(() => {
    const current = subject();
    return current && isOnline(current.envId) && !isUploading(uploads()[id() ?? ""]) ? fileKey(current) : null;
  });
  const result = resource(key, async (identity, info) => {
    const current = subject();
    const value = current ? await mint(current, false, info.refetching) : null;
    return { identity, value };
  });
  const value = computed<AssetView | null | undefined>(() => {
    const loaded = result();
    if (!key() || loaded?.identity !== key()) return result.error() ? null : undefined;
    return loaded?.value;
  });
  const timer = pending();
  watch(value, (asset) => {
    timer.cancel();
    if (asset) timer.after(Math.max(1000, asset.refreshAt - Date.now()), result.refetch);
  });
  watch(env, (id) => id ? Client.onAssetReset(id, () => result.refetch()) : undefined);
  const denied = () => {
    const id = env();
    return !!id && isOnline(id) && !previewAllowed(id);
  };
  const local = () => uploads()[id() ?? ""]?.local === true;
  return { value, local, denied, loading: result.loading, retry: result.refetch, offline: () => !!env() && !isOnline(env() ?? "") };
}

declare const parent: {
  document: { createElement: (tag: "a") => { href: string; rel: string; click(): void } };
  fetch: typeof fetch;
};

export async function fileAction(subject: FileSubject, action: AssetAction): Promise<ActionResult> {
  if (platform.os !== "web") return Client.assetAction(input(subject), action);
  const asset = await mint(subject, true, true);
  if (!asset) return { ok: false, code: "notFound" };
  const response = await parent.fetch(asset.url, { method: "HEAD" });
  if (!response.ok || Number(response.headers.get("content-length")) !== asset.sizeBytes) return { ok: false, code: "notFound" };
  const link = parent.document.createElement("a");
  link.href = asset.url;
  link.rel = "noreferrer";
  link.click();
  return { ok: true };
}
