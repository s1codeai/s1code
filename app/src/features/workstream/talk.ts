import { t } from "nsh/i18n";
import { appendDraftContext, draftOf, requestDraftFocus, setDraft } from "../../shared/drafts";
import { report } from "../../shared/feedback";
import { threadTitle } from "../../shared/names";
import { hideWorkbench, toggleWorkbenchMaximized, workbenchCoversChat, workbenchIsMaximized } from "../../shared/panes";
import { showAsk } from "../../shared/projectPanel";
import { currentThread, openThread } from "../../store/selection";
import { approvalsFor, threadKey, threads } from "../../store/session";
import type { ApprovalView, ThreadRef, ThreadView } from "../../store/types";
import { askCard } from "../../store/workstreams";
import { asksInChat } from "./asks";
import { contextLabel } from "../composer/mentions";
import { threadToken } from "../composer/richDraft";
import type { ProjectItemRecord } from "./items";
import { closeProjectViewer } from "./viewer";

export type TalkStart = "chat" | "memory" | "watch" | "routine" | "brief";

const starts: Record<TalkStart, () => string> = {
  chat: () => t("talk.start.chat"),
  memory: () => t("talk.start.memory"),
  watch: () => t("talk.start.watch"),
  routine: () => t("talk.start.routine"),
  brief: () => t("talk.start.brief"),
};
export const talkStart = (start: TalkStart) => starts[start]();

export const chatToken = (chat: ThreadView) => threadToken(contextLabel(threadTitle(chat)), chat.threadId);

function uncoverChat(project: ThreadRef) {
  closeProjectViewer();
  const shown = currentThread();
  if (!shown || threadKey(shown) !== threadKey(project)) openThread(project.threadId, project.envId);
  if (workbenchIsMaximized()) toggleWorkbenchMaximized();
  if (workbenchCoversChat()) hideWorkbench();
}

function toChat(project: ThreadRef) {
  uncoverChat(project);
  requestDraftFocus(project);
}

export function toAskOf(project: ThreadRef, chat: ThreadRef) {
  uncoverChat(project);
  showAsk(project, { from: chat.threadId });
}

export function toApproval({ requestId, threadId, envId }: ApprovalView) {
  const project = threads().find((thread) => asksInChat(thread) && approvalsFor(thread.threadId, thread.envId).some((approval) => approval.requestId === requestId));
  if (!project) return openThread(threadId, envId);
  uncoverChat(project);
  showAsk(project, { itemId: askCard(requestId) });
}

export function talkAbout(project: ThreadRef, ...records: ProjectItemRecord[]) {
  if (!records.every((record) => appendDraftContext(project, record))) return report({ ok: false });
  toChat(project);
}

export function talkAboutChat(project: ThreadRef, chat: ThreadView, ...records: ProjectItemRecord[]) {
  const token = chatToken(chat);
  const draft = draftOf(project);
  if (!draft.includes(token)) setDraft(project, `${draft && !/\s$/.test(draft) ? `${draft} ` : draft}${token} `);
  talkAbout(project, ...records);
}

export function startTalk(project: ThreadRef, start: TalkStart) {
  const text = talkStart(start);
  const draft = draftOf(project);
  if (!draft.endsWith(text)) setDraft(project, [draft.trimEnd(), text].filter(Boolean).join("\n"));
  toChat(project);
}
