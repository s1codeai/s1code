import { t } from "nsh/i18n";
import { archiveThread, currentThread, type ThreadView } from "../../store/client";
import { reportAsync } from "../composer/Composer";
import { prefs } from "../settings/prefs";
import { confirmIf } from "./confirm";

export async function archiveWithConfirm(thread?: ThreadView) {
  const target = thread ?? currentThread();
  if (!target) return;
  const ok = await confirmIf(prefs().confirmArchive, {
    title: t("archive.confirmTitle"),
    body: t("archive.confirmBody", { title: target.title || t("thread.untitled") }),
    action: t("more.archive"),
  });
  if (ok) reportAsync(archiveThread(target));
}
