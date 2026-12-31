import { signal } from "nsh";
import type { FileSubject } from "../../store/assets";
import { threadOf } from "../../store/session";
import type { PullRequestView, ThreadRef, ThreadView } from "../../store/types";

type Shown = { project: ThreadRef; chatId?: string } & ({ kind: "file"; path: string } | { kind: "pull"; url: string });

const shown = signal<Shown | null>(null);

export const projectViewer = () => shown();
export const closeProjectViewer = () => shown.set(null);

export const projectFile = ({ envId, threadId }: ThreadRef, path: string): FileSubject => ({ kind: "workspace", envId, threadId, path });

const refOf = ({ envId, threadId }: ThreadRef): ThreadRef => ({ envId, threadId });
const chatIn = (project: ThreadRef, threadId: string | null | undefined) =>
  threadId && threadId !== project.threadId && threadOf(threadId, project.envId) ? threadId : undefined;

export function showProjectFile(project: ThreadRef, path: string, threadId?: string | null) {
  shown.set({ kind: "file", project: refOf(project), path, chatId: chatIn(project, threadId) });
}

export function showProjectPull(project: ThreadView, chat: ThreadView, pr: Pick<PullRequestView, "url">) {
  shown.set({ kind: "pull", project: refOf(project), url: pr.url, chatId: chat.threadId });
}
