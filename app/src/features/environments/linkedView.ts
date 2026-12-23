import { signal } from "nsh";
import { environmentOf, LOCAL } from "../../store/session";

export type LinkedTarget = { source: string; envId: string; threadId: string };
export const linkedTarget = signal<LinkedTarget | null>(null);

export function previewLinkedThread(source: string, envId: string, threadId: string) {
  if (envId === LOCAL || source === envId || environmentOf(envId)?.connection === "online") return false;
  linkedTarget.set({ source, envId, threadId });
  return true;
}
