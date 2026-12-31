import { computed, platform } from "nsh";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import { snapshotResource } from "../lib/snapshot";
import { pending } from "../lib/timers";
import { hasPermission, isOnline, LOCAL, rootOf, threadOf } from "./session";
import { workspaceFileRead } from "./threads";
import type { ActionResult, AssetAction, AssetInput, AssetView, AttachmentView, PreviewKind } from "./types";
import { openedWebAsset, webAsset } from "./webAssets";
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
  return JSON.stringify([envId, threadId, kind, subject.path, thread && rootOf(thread)]);
}

function fileVersion(subject: FileSubject) {
  if (subject.kind === "attachment" || !subject.threadId) return fileKey(subject);
  return JSON.stringify([fileKey(subject), threadOf(subject.threadId, subject.envId)?.gitStatus?.headSha]);
}

function input(subject: FileSubject): AssetInput {
  const { envId, threadId } = subject;
  return subject.kind === "attachment"
    ? { envId, threadId, attachment: subject.attachment }
    : { envId, threadId, path: subject.path };
}

const previewAllowed = (envId: string) => envId === LOCAL || hasPermission(envId, "previewForward");

const throughWorker = (envId: string) => platform.os === "web" && envId !== LOCAL;

async function mint(subject: FileSubject, download: boolean, renew: boolean) {
  if (!previewAllowed(subject.envId)) return null;
  const asset = await Client.assetUrl(input(subject), download ? "download" : "view", renew);
  return asset && throughWorker(subject.envId) ? webAsset(subject.envId, asset) : asset;
}

function saved(subject: FileSubject) {
  if (isOnline(subject.envId) && !previewAllowed(subject.envId)) return null;
  const recent = Client.recentAsset(input(subject), "view");
  if (!recent || !throughWorker(subject.envId)) return recent;
  const value = openedWebAsset(subject.envId, recent.value);
  return value && { ...recent, value };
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
  const file = computed(() => {
    const current = subject();
    return current && !isUploading(uploads()[id() ?? ""]) ? fileKey(current) : null;
  });
  const version = computed(() => {
    const current = subject();
    return current && file() !== null && isOnline(current.envId) ? fileVersion(current) : null;
  });
  let renew = false;
  const result = snapshotResource<AssetView | null>(version, () => {
    const current = subject();
    return current && saved(current);
  }, async () => {
    const current = subject();
    const renewing = renew;
    renew = false;
    return current && mint(current, false, renewing);
  }, { scope: () => file() ?? "" });
  type Shown = { file: string; asset: AssetView | null | undefined };
  const shown = computed<Shown | null>((previous: Shown | null | undefined) => {
    const current = subject();
    const key = file();
    if (!current || key === null) return null;
    if (version() !== null) return { file: key, asset: result.error() ? null : result() };
    return previous?.file === key && previous.asset ? previous : { file: key, asset: saved(current)?.value };
  });
  const value = computed(() => shown()?.asset);
  const timer = pending();
  watch(value, (asset) => {
    timer.cancel();
    if (asset && asset.kind !== "image") timer.after(Math.max(1000, asset.refreshAt - Date.now()), result.refetch);
  });
  watch(env, (id) => id ? Client.onAssetReset(id, () => result.refetch()) : undefined);
  const retry = () => {
    renew = true;
    result.refetch();
  };
  const denied = () => {
    const id = env();
    return !!id && isOnline(id) && !previewAllowed(id);
  };
  const local = () => uploads()[id() ?? ""]?.local === true;
  return { value, local, denied, loading: result.loading, retry, offline: () => !!env() && !isOnline(env() ?? "") };
}

const textLimit = 4 * 1024 * 1024;

export async function fileText(subject: FileSubject): Promise<{ text: string; partial: boolean }> {
  if (subject.kind === "workspace") {
    if (!subject.threadId) throw new Error("Missing file target");
    const file = await workspaceFileRead({ envId: subject.envId, threadId: subject.threadId }, subject.path);
    if (file.error || file.binary) throw new Error(file.error ?? "Not a text file");
    return { text: file.text, partial: file.truncated };
  }
  const asset = await mint(subject, false, true);
  if (!asset) throw new Error("File unavailable");
  if (!asset.sizeBytes) return { text: "", partial: false };
  const reply = await fetch(asset.url, { headers: { Range: `bytes=0-${textLimit - 1}` } });
  if (!reply.ok) throw new Error("File unavailable");
  return { text: await reply.text(), partial: asset.sizeBytes > textLimit };
}

export async function storedPath(subject: AttachmentSubject): Promise<string> {
  const path = await Client.assetPath(input(subject));
  if (!path) throw new Error("File unavailable");
  return path;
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
