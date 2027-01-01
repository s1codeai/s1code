import { t } from "nsh/i18n";
import { threadTitle } from "../../../shared/names";
import { threadOf } from "../../../store/session";
import type { ChatHost } from "../../thread/host";
import { waitsFor } from "../chatLine";
import { openChat } from "./Said";
import { openProjectItem, projectOfThread } from "../openItem";

export const projectHost: ChatHost = {
  briefedBy(thread) {
    const project = thread && !thread.workstream ? projectOfThread(thread.threadId, thread.envId) : undefined;
    return project && t("workstream.chat.brief", { project: threadTitle(project) });
  },
  waitsFor,
  openChat(from, chat) {
    const project = from && projectOfThread(from.threadId, from.envId);
    if (!project || threadOf(chat.threadId, chat.envId)?.parentThreadId !== project.threadId) return false;
    openChat(project, chat.threadId, chat.envId);
    return true;
  },
  openItem({ threadId, envId }, record) {
    const project = projectOfThread(threadId, envId);
    if (project) openProjectItem(project, record);
  },
};
