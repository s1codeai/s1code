import { t } from "nsh/i18n";
import { threadTitle } from "../../../shared/names";
import type { ChatHost } from "../../thread/host";
import { waitsFor } from "../chatLine";
import { ChatFiles } from "./ChatFiles";
import { openProjectItem, projectOfThread } from "../openItem";

export const projectHost: ChatHost = {
  briefedBy(thread) {
    const project = thread && !thread.workstream ? projectOfThread(thread.threadId, thread.envId) : undefined;
    return project && t("workstream.chat.brief", { project: threadTitle(project) });
  },
  waitsFor,
  openItem({ threadId, envId }, record) {
    const project = projectOfThread(threadId, envId);
    if (project) openProjectItem(project, record);
  },
  ownsFiles: (thread) => !!thread && projectOfThread(thread.threadId, thread.envId) !== undefined,
  files: (itemIds) => <ChatFiles itemIds={itemIds} />,
};
