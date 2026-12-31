import { signal, untracked } from "nsh";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import type { UploadStage, UploadView } from "./types";

export type UploadViews = Record<string, UploadView | undefined>;

const moving: Record<UploadStage, boolean> = {
  reading: true,
  queued: true,
  sending: true,
  ready: false,
  failed: false,
};

export const isUploading = (upload: UploadView | undefined) => upload !== undefined && moving[upload.stage];

export function watchUploads(ids: () => string[]): () => UploadViews {
  const read = (list: string[]): UploadViews => Object.fromEntries(list.map((id) => [id, Client.upload(id) ?? undefined]));
  const views = signal(read(untracked(ids)));
  watch(ids, (list) => {
    views.set(read(list));
    const stops = list.map((id) => Client.onUpload(id, (view) => views.update((current) => ({ ...current, [id]: view }))));
    return () => {
      for (const stop of stops) stop();
    };
  });
  return () => views();
}

export function uploadPercent(uploads: (UploadView | undefined)[]): number | null {
  let sent = 0;
  let size = 0;
  for (const upload of uploads) {
    if (!upload) continue;
    size += upload.sizeBytes;
    sent += upload.stage === "ready" ? upload.sizeBytes : upload.sentBytes;
  }
  return sent > 0 ? Math.floor((sent / size) * 100) : null;
}

export const retryUpload = (id: string) => Client.retryUpload(id);
