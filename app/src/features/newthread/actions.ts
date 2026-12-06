import { platform, signal } from "nsh";
import { t } from "nsh/i18n";
import { addProject, addProjectAt, type ActionResult, type FailureCode } from "../../store/client";
import { failureText } from "../shell/failures";
import { reportAsync } from "../shell/feedback";

export const folderPromptOpen = signal(false);

export function folderFailure(code: FailureCode | null | undefined): string {
  if (code === "invalidParams") return t("failure.invalidFolder");
  if (code === "notFound") return t("failure.folderNotFound");
  if (code === "alreadyExists") return t("failure.workspaceExists");
  return failureText(code);
}

export function pickProject() {
  if (platform.os === "web") {
    folderPromptOpen.set(true);
    return;
  }
  reportAsync(
    addProject(t("new.pickFolder")).then((result) => result ?? { ok: true }),
    folderFailure,
  );
}

export function openFolderPath(path: string): Promise<ActionResult> {
  return addProjectAt(path.trim());
}
