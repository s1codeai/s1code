import { computed, context } from "nsh";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import { snapshotResource } from "../lib/snapshot";
import { isHostPath, isOnline, rootOf, threadOf } from "./session";
import type { ThreadRef } from "./types";
import { watchUploads } from "./uploads";

type Shown = { key: string; url: string | null | undefined };

export const DraftImageThread = context<() => string | null>(() => null);

export type ImageTarget =
  | (ThreadRef & { kind: "workspace"; path: string; revision?: string })
  | (ThreadRef & { kind: "viewed"; itemId: string })
  | (ThreadRef & { kind: "tool"; itemId: string; index: number; updatedAt: number })
  | { kind: "attachment"; envId: string; threadId: string | null; id: string };

function imageKey(target: ImageTarget) {
  const { kind, envId, threadId } = target;
  switch (target.kind) {
    case "attachment": return Client.attachmentImageKey(envId, threadId, target.id);
    case "viewed": return JSON.stringify([kind, envId, threadId, target.itemId]);
    case "tool": return JSON.stringify([kind, envId, threadId, target.itemId, target.index, target.updatedAt]);
    case "workspace": {
      const thread = isHostPath(target.path) ? undefined : threadOf(target.threadId, envId);
      return JSON.stringify([kind, envId, threadId, rootOf(thread), thread?.gitStatus?.branch, thread?.gitStatus?.headSha, target.path, target.revision]);
    }
  }
}

function readImage(target: ImageTarget, key: string) {
  switch (target.kind) {
    case "attachment": return Client.attachmentImageRead(target.envId, target.threadId, target.id, key);
    case "viewed": return Client.viewedImageRead(target.envId, target.threadId, target.itemId, key);
    case "tool": return Client.toolOutputImageRead(target.envId, target.threadId, target.itemId, target.index, key);
    case "workspace": return Client.workspaceImageRead(target.envId, target.threadId, target.path, key);
  }
}

const reading = new Map<string, ReturnType<typeof readImage>>();

function sharedRead(target: ImageTarget, key: string) {
  const pending = reading.get(key);
  if (pending) return pending;
  const read = readImage(target, key).finally(() => reading.delete(key));
  reading.set(key, read);
  return read;
}

export async function imageData(target: ImageTarget): Promise<string> {
  const src = await sharedRead(target, imageKey(target));
  if (!src) throw new Error("Image unavailable");
  return src;
}

const onScreen = new Map<string, { url: string; views: number }>();

function keepOnScreen(key: string, url: string) {
  const entry = onScreen.get(key) ?? { url, views: 0 };
  entry.views += 1;
  onScreen.set(key, entry);
  return () => {
    entry.views -= 1;
    if (!entry.views) onScreen.delete(key);
  };
}

function savedImage(key: string, mutable: boolean) {
  const shown = mutable ? undefined : onScreen.get(key);
  return shown ? { value: shown.url, fresh: true } : Client.recentImage(key, mutable);
}

export function chatImage(source: () => ImageTarget | string | null) {
  const draftThread = DraftImageThread();
  const input = computed(source);
  const target = computed(() => {
    const value = input();
    if (typeof value === "string") return null;
    if (value?.kind === "attachment" && value.threadId === null) return { ...value, threadId: draftThread() };
    return value;
  });
  const key = computed(() => {
    const value = target();
    return value ? imageKey(value) : null;
  });
  const attachment = computed(() => {
    const value = target();
    return value?.kind === "attachment" ? value.id : null;
  });
  const uploads = watchUploads(() => {
    const id = attachment();
    return id === null ? [] : [id];
  });
  const readable = computed(() => {
    const value = target();
    if (!value) return null;
    const upload = uploads()[attachment() ?? ""];
    if (upload?.stage === "reading") return null;
    return upload?.local || isOnline(value.envId) ? key() : null;
  });
  const image = snapshotResource<string | null>(readable, (id) => savedImage(id, target()?.kind === "workspace"), async (id) => {
    const value = target();
    if (!value) return null;
    return (await sharedRead(value, id)) ?? null;
  });
  const shown = computed<Shown | null>((previous: Shown | null | undefined) => {
    const id = key();
    if (!id) return null;
    if (!readable()) {
      if (previous?.key === id) return previous;
      const kept = savedImage(id, target()?.kind === "workspace");
      return kept ? { key: id, url: kept.value } : null;
    }
    return { key: id, url: image.error() ? null : image() };
  });
  watch(shown, (current) => {
    if (current?.url) return keepOnScreen(current.key, current.url);
  });
  return {
    key,
    src: computed(() => {
      const value = input();
      return typeof value === "string" || value === null ? value : shown()?.url;
    }),
  };
}
