import { watch } from "../../lib/reactive";
import { setOwnPage, type OwnPage, type WorkbenchPane } from "../../shared/panes";
import { adoptRetiredSides, showAsk, showProjectTab, setProjectSide, uncoverProject } from "../../shared/projectPanel";
import { currentEnvId, currentThread, currentThreadId, openThread } from "../../store/selection";
import { parentOf, threadByKey, threadKey } from "../../store/session";
import type { ThreadRef, ThreadView } from "../../store/types";
import { openExternal } from "../workbench/browser/forward";
import { childrenOf } from "./actions";
import { closeProjectViewer, projectViewer, showInProject, type ProjectView } from "./viewer";

const isShown = ({ envId, threadId }: ThreadRef) => currentThreadId() === threadId && currentEnvId() === envId;

export function projectAbove(chat: ThreadView | undefined): ThreadView | undefined {
  const passed = new Set<string>();
  let at = chat;
  while (at && !passed.has(threadKey(at))) {
    if (at.workstream) return at;
    if (isShown(at)) return undefined;
    passed.add(threadKey(at));
    const parent = parentOf(at);
    at = parent && threadByKey(threadKey(parent));
  }
  return undefined;
}

const fileOf = (chat: ThreadView, pane: Extract<WorkbenchPane, { kind: "file" }>): ProjectView =>
  ({ kind: "file", subject: pane.asset ?? { kind: "workspace", envId: chat.envId, threadId: chat.threadId, path: pane.path }, source: pane.source, gallery: pane.gallery });

function viewOf(project: ThreadView, chat: ThreadView, pane: WorkbenchPane): ProjectView | undefined {
  const { envId, threadId } = chat;
  const around = chat === project ? undefined : { kind: "chat", chat: { envId, threadId } } as const;
  switch (pane.kind) {
    case "file": return fileOf(chat, pane);
    case "render": return { kind: "render", chat: { envId: pane.envId, threadId: pane.threadId }, attachmentId: pane.attachmentId, title: pane.title };
    case "pr": return { kind: "pull", chat: { envId, threadId }, url: pane.url, number: pane.number, stackAnchor: pane.stackAnchor, issueAnchor: pane.issueAnchor };
    case "issue": return { kind: "issue", chat: { envId, threadId }, url: pane.url, displayKey: pane.displayKey };
    case "chat": return pane.threadId === null ? undefined : { kind: "chat", chat: { envId: pane.envId, threadId: pane.threadId } };
    case "browser": return pane.asset && { kind: "file", subject: pane.asset };
    case "changes": case "files": case "history": case "linked": case "crew": case "terminal": return around;
  }
}

function open(key: string, pane: WorkbenchPane) {
  const chat = threadByKey(key);
  const project = projectAbove(chat);
  if (!chat || !project) return;
  if (pane.kind === "browser" && !pane.asset) return void openExternal(pane.location().url, chat);
  const view = viewOf(project, chat, pane);
  if (!isShown(project)) openThread(project.threadId, project.envId);
  if (view) {
    if (view.kind === "chat") showAsk(project, { from: view.chat.threadId });
    return showInProject(project, view);
  }
  if (pane.kind !== "linked" && pane.kind !== "crew") return;
  showProjectTab(project, "chats");
  setProjectSide(project, true);
}

const page: OwnPage = {
  holds: (key) => projectAbove(threadByKey(key)) !== undefined,
  open,
  family(key) {
    const project = projectAbove(threadByKey(key));
    return project ? [project, ...childrenOf(project)] : [];
  },
};

export function trackProjectPage() {
  adoptRetiredSides();
  watch(() => page, setOwnPage);
  watch(() => `${currentEnvId() ?? ""}/${currentThreadId() ?? ""}`, uncoverProject);
  watch(() => {
    const project = projectViewer()?.project;
    return project !== undefined && !isShown(project);
  }, (left) => { if (left) closeProjectViewer(); });
}

export const shownProject = () => {
  const thread = currentThread();
  return thread?.workstream ? thread : undefined;
};
