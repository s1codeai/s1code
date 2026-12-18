import { platform, signal } from "nsh";
import { t } from "nsh/i18n";
import { addProject } from "../../store/threads";
import { defaultEnvId, LOCAL } from "../../store/session";
import type { FailureCode } from "../../store/types";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";

export const addProjectTarget = signal<{ envId: string; query: string } | null>(null);

export const addProjectIn = (envId: string, query = "") => addProjectTarget.set({ envId, query });
export const openAddProject = () => addProjectIn(defaultEnvId());

export function folderFailure(code: FailureCode | null | undefined): string {
  if (code === "invalidParams") return t("failure.invalidFolder");
  if (code === "notFound") return t("failure.folderNotFound");
  if (code === "alreadyExists") return t("failure.workspaceExists");
  return failureText(code);
}

export const choosesFolderNatively = (envId: string) => platform.os !== "web" && envId === LOCAL;

export function pickProject(envId: string = defaultEnvId()) {
  if (!choosesFolderNatively(envId)) {
    addProjectIn(envId, "~/");
    return;
  }
  reportAsync(
    addProject(t("new.pickFolder")).then((result) => result ?? { ok: true }),
    folderFailure,
  );
}
