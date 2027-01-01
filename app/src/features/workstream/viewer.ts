import { signal } from "nsh";
import { fileKey, type FileSubject } from "../../store/assets";
import { threadKey, threadOf } from "../../store/session";
import type { PullRequestView, ThreadRef, ThreadView } from "../../store/types";
import { dismissResult } from "../../ui/Result";

export type MemoryShown = "all" | "yours" | "learned";
export type ProjectPage =
  | { kind: "watch"; watchId?: string }
  | { kind: "routine"; routineId: string }
  | { kind: "memory"; text?: string; shown?: MemoryShown }
  | { kind: "brief" };
export type ViewedFile = { kind: "file"; subject: FileSubject; source?: boolean; gallery?: FileSubject[]; chatId?: string };
export type ProjectView =
  | ViewedFile
  | { kind: "render"; chat: ThreadRef; attachmentId: string; title: string }
  | { kind: "pull"; chat: ThreadRef; url: string; number: number; stackAnchor?: string; issueAnchor?: string }
  | { kind: "issue"; chat: ThreadRef; url: string; displayKey: string }
  | { kind: "chat"; chat: ThreadRef; model?: boolean }
  | ProjectPage;

type Shown = { project: ThreadRef; below: readonly ProjectView[]; top: ProjectView; maker: string | null };

const shown = signal<Shown | null>(null);

export const projectViewer = () => shown();
export const closeProjectViewer = () => shown.set(null);
export const viewed = (): ProjectView | undefined => shown()?.top;
export const canLeaveView = () => (shown()?.below.length ?? 0) > 0;

const refOf = ({ envId, threadId }: ThreadRef): ThreadRef => ({ envId, threadId });

export function viewKey(view: ProjectView): string {
  switch (view.kind) {
    case "file": return `file\n${fileKey(view.subject)}\n${view.source === true}`;
    case "render": return `render\n${view.attachmentId}`;
    case "pull": case "issue": return `${view.kind}\n${view.url}`;
    case "chat": return `chat\n${threadKey(view.chat)}`;
    case "watch": return `watch\n${view.watchId ?? ""}`;
    case "routine": return `routine\n${view.routineId}`;
    case "memory": return `memory\n${view.shown ?? ""}\n${view.text ?? ""}`;
    case "brief": return view.kind;
  }
}

export function makerOf(project: ThreadRef, view: ProjectView | undefined): ThreadView | undefined {
  if (!view) return undefined;
  const maker = () => {
    switch (view.kind) {
      case "file": return { envId: project.envId, threadId: view.chatId ?? view.subject.threadId };
      case "render": case "pull": case "issue": return view.chat;
      case "chat": case "watch": case "routine": case "memory": case "brief": return undefined;
    }
  };
  const chat = maker();
  return chat?.threadId && chat.threadId !== project.threadId ? threadOf(chat.threadId, chat.envId) : undefined;
}

export function showInProject(project: ThreadRef, view: ProjectView) {
  dismissResult();
  shown.update((current) => {
    if (!current || threadKey(current.project) !== threadKey(project)) return { project: refOf(project), below: [], top: view, maker: null };
    if (viewKey(current.top) === viewKey(view)) return { ...current, top: view };
    const maker = makerOf(project, view)?.threadId;
    return { ...current, below: [...current.below, current.top], top: view, maker: maker && maker === current.maker ? maker : null };
  });
}

export const turnView = (view: ProjectView) => shown.update((current) => current && { ...current, top: view });

export function leaveView() {
  shown.update((current) => {
    const top = current?.below.at(-1);
    return current && top ? { ...current, below: current.below.slice(0, -1), top, maker: null } : null;
  });
}

export const makerShown = () => shown()?.maker ?? null;
export const toggleMaker = (chat: ThreadRef) =>
  shown.update((current) => current && { ...current, maker: current.maker === chat.threadId ? null : chat.threadId });

export const projectFile = ({ envId, threadId }: ThreadRef, path: string, revision?: number): FileSubject => ({ kind: "workspace", envId, threadId, path, revision });

export const showProjectPage = (project: ThreadRef, page: ProjectPage) => showInProject(project, page);
export const showProjectChat = (project: ThreadRef, chat: ThreadRef, model = false) => showInProject(project, { kind: "chat", chat: refOf(chat), model });
export const showProjectFile = (project: ThreadRef, path: string, threadId?: string | null) =>
  showInProject(project, { kind: "file", subject: projectFile(project, path), chatId: threadId ?? undefined });
export const showProjectPull = (project: ThreadRef, chat: ThreadRef, pr: Pick<PullRequestView, "url" | "number">) =>
  showInProject(project, { kind: "pull", chat: refOf(chat), url: pr.url, number: pr.number });
