import { t } from "nsh/i18n";
import { archiveThread } from "../../store/threads";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { reportAsync } from "../../shared/feedback";
import { prefs } from "../settings/prefs";
import { confirmIf } from "../../shared/confirm";
import { threadTitle } from "../../shared/names";

export async function archiveWithConfirm(thread?: ThreadView) {
  const target = thread ?? currentThread();
  if (!target) return;
  const ok = await confirmIf(prefs().confirmArchive, {
    title: t("archive.confirmTitle"),
    target: { icon: "chat", name: threadTitle(target) },
    body: t("archive.confirmBody"),
    action: t("more.archive"),
  });
  if (ok) reportAsync(archiveThread(target));
}
