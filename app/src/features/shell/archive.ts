import { t } from "nsh/i18n";
import { archiveThread } from "../../store/threads";
import { currentThread } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { prefs } from "../settings/prefs";
import { confirmAndRunIf } from "../../shared/confirm";
import { threadTitle } from "../../shared/names";

export async function archiveWithConfirm(thread?: ThreadView) {
  const target = thread ?? currentThread();
  if (!target) return;
  await confirmAndRunIf(prefs().confirmArchive, {
    title: t("archive.confirmTitle"),
    target: { icon: "chat", name: threadTitle(target) },
    body: t("archive.confirmBody"),
    action: t("more.archive"),
  }, () => archiveThread(target));
}
