import { colorScheme, computed, platform } from "nsh";
import { Client } from "s1-native";
import { rememberRecent } from "../lib/collections";
import { watch } from "../lib/reactive";
import { snapshotResource } from "../lib/snapshot";
import { pending } from "../lib/timers";
import { hasPermission, isOnline, LOCAL, rootOf, threadOf } from "./session";
import { workspaceFileRead } from "./threads";
import type { ActionResult, AssetAction, AssetInput, AssetPurpose, AssetView, AttachmentView, PreviewKind } from "./types";
import { openedWebAsset, webAsset } from "./webAssets";
import { isUploading, watchUploads } from "./uploads";

export type AttachmentSubject = { kind: "attachment"; envId: string; threadId: string | null; attachment: AttachmentView };
export type WorkspaceSubject = { kind: "workspace"; envId: string; threadId: string | null; path: string; line?: number; revision?: number };
export type FileSubject = AttachmentSubject | WorkspaceSubject;
export type SourceSubject = { kind: "source"; envId: string; threadId: string; url: string };
type AssetSubject = FileSubject | SourceSubject;

export function attachmentKind(file: AttachmentView): PreviewKind {
  return Client.previewKind(file.name, file.mimeType);
}

export const pathKind = (path: string): PreviewKind => Client.previewKind(path, null);

export function fileKind(subject: FileSubject): PreviewKind {
  return subject.kind === "attachment" ? attachmentKind(subject.attachment) : pathKind(subject.path);
}

export const filePath = (subject: FileSubject) => subject.kind === "attachment" ? subject.attachment.name : subject.path;

export function fileKey(subject: AssetSubject) {
  const { envId, threadId, kind } = subject;
  if (kind === "source") return JSON.stringify([envId, kind, subject.url]);
  if (kind === "attachment") return JSON.stringify([envId, threadId, kind, subject.attachment.id]);
  const thread = threadId && threadOf(threadId, envId);
  return JSON.stringify([envId, threadId, kind, subject.path, thread && rootOf(thread)]);
}

function fileVersion(subject: AssetSubject) {
  if (subject.kind !== "workspace" || !subject.threadId) return fileKey(subject);
  return JSON.stringify([fileKey(subject), threadOf(subject.threadId, subject.envId)?.gitStatus?.headSha, subject.revision]);
}

const minted = new Map<string, number>();
const revisionOf = (subject: AssetSubject) => subject.kind === "workspace" ? subject.revision : undefined;
const mintedKey = (subject: AssetSubject, purpose: AssetPurpose) => `${purpose}\n${fileKey(subject)}`;
const outdated = (subject: AssetSubject, purpose: AssetPurpose) => revisionOf(subject) !== undefined && minted.get(mintedKey(subject, purpose)) !== revisionOf(subject);

function input(subject: AssetSubject): AssetInput {
  const { envId, threadId } = subject;
  switch (subject.kind) {
    case "attachment": return { envId, threadId, attachment: subject.attachment };
    case "workspace": return { envId, threadId, path: subject.path };
    case "source": return { envId, threadId, source: subject.url };
  }
}

const previewAllowed = (envId: string) => envId === LOCAL || hasPermission(envId, "previewForward");

const throughWorker = (envId: string) => platform.os === "web" && envId !== LOCAL;

async function mint(subject: AssetSubject, purpose: AssetPurpose, renew: boolean) {
  if (!previewAllowed(subject.envId)) return null;
  const asset = await Client.assetUrl(input(subject), purpose, renew);
  return asset && throughWorker(subject.envId) ? webAsset(subject.envId, asset) : asset;
}

const AGAIN_MS = 600_000;
const missing = new Map<string, { at: number; reply: Promise<AssetView | null> }>();

function mintOnce(subject: AssetSubject, purpose: AssetPurpose, renew: boolean) {
  if (subject.kind !== "source") return mint(subject, purpose, renew);
  const key = mintedKey(subject, purpose);
  const earlier = missing.get(key);
  if (earlier && !renew && Date.now() - earlier.at < AGAIN_MS) return earlier.reply;
  const reply = mint(subject, purpose, renew);
  rememberRecent(missing, key, { at: Date.now(), reply }, 500);
  const found = (asset: AssetView | null) => { if (asset || !isOnline(subject.envId)) missing.delete(key); };
  reply.then(found, () => missing.delete(key));
  return reply;
}

function saved(subject: AssetSubject, purpose: AssetPurpose) {
  if (isOnline(subject.envId) && !previewAllowed(subject.envId)) return null;
  if (outdated(subject, purpose)) return null;
  const recent = Client.recentAsset(input(subject), purpose);
  if (!recent || !throughWorker(subject.envId)) return recent;
  const value = openedWebAsset(subject.envId, recent.value);
  return value && { ...recent, value };
}

const viewed = (): AssetPurpose => "view";
const coverLook = (): AssetPurpose => colorScheme() === "dark" ? "darkCover" : "cover";

export const coverResource = (source: () => FileSubject | null) => assetResource(source, coverLook);

export const sourceResource = (source: () => SourceSubject | null, purpose: Extract<AssetPurpose, "logo" | "cover">) => assetResource(source, () => purpose);

export function assetResource(source: () => AssetSubject | null, purpose: () => AssetPurpose = viewed) {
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
  const online = computed(() => isOnline(env() ?? ""));
  const file = computed(() => {
    const current = subject();
    return current && !isUploading(uploads()[id() ?? ""]) ? fileKey(current) : null;
  });
  const version = computed(() => {
    const current = subject();
    return current && file() !== null ? `${purpose()}\n${fileVersion(current)}` : null;
  });
  let renew = false;
  const result = snapshotResource<AssetView | null>(version, () => {
    const current = subject();
    return current && saved(current, purpose());
  }, async () => {
    const current = subject();
    if (!current) return null;
    const wanted = purpose();
    const renewing = renew || outdated(current, wanted);
    renew = false;
    const asset = await mintOnce(current, wanted, renewing);
    const revision = revisionOf(current);
    if (asset && revision !== undefined) rememberRecent(minted, mintedKey(current, wanted), revision, 500);
    return asset;
  }, { scope: () => file() ?? "", online });
  const value = computed(() => result.error() ? null : result());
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
  const denied = () => online() && !previewAllowed(env() ?? "");
  const local = () => uploads()[id() ?? ""]?.local === true;
  return { value, local, denied, loading: result.loading, retry, offline: () => !!env() && !online() };
}

const textLimit = 4 * 1024 * 1024;

export async function fileText(subject: FileSubject): Promise<{ text: string; partial: boolean }> {
  if (subject.kind === "workspace") {
    if (!subject.threadId) throw new Error("Missing file target");
    const file = await workspaceFileRead({ envId: subject.envId, threadId: subject.threadId }, subject.path);
    if (file.error || file.binary) throw new Error(file.error ?? "Not a text file");
    return { text: file.text, partial: file.truncated };
  }
  const asset = await mint(subject, "view", true);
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
  const asset = await mint(subject, "download", true);
  if (!asset) return { ok: false, code: "notFound" };
  const response = await parent.fetch(asset.url, { method: "HEAD" });
  if (!response.ok || Number(response.headers.get("content-length")) !== asset.sizeBytes) return { ok: false, code: "notFound" };
  const link = parent.document.createElement("a");
  link.href = asset.url;
  link.rel = "noreferrer";
  link.click();
  return { ok: true };
}
