import { json, persisted } from "../lib/persisted";
import type { LaunchChoice } from "./launches";

export type NewDraft = { choice: LaunchChoice; startedAt: number };

const isRecord = (data: unknown): data is Record<string, unknown> => typeof data === "object" && data !== null;

function isNewDraft(data: unknown): data is NewDraft {
  if (!isRecord(data) || typeof data.startedAt !== "number" || !isRecord(data.choice)) return false;
  const { key, envId, session, agentId, permission, selection, workspace } = data.choice;
  return [key, envId, agentId, permission].every((value) => typeof value === "string")
    && (session === null || typeof session === "string") && isRecord(selection) && isRecord(workspace);
}

const list = persisted<NewDraft[]>("new-chat-drafts", [], json((data) =>
  Array.isArray(data) && data.every(isNewDraft) ? data : undefined));

export const newDrafts = () => list();
export const saveNewDrafts = (drafts: NewDraft[]) => list.set(drafts);
