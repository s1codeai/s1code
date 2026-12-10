import { platform, signal } from "nsh";
import { t } from "nsh/i18n";
import { addProject, addProjectAt } from "../../store/threads";
import { defaultEnvId, LOCAL } from "../../store/session";
import type { ActionResult, FailureCode } from "../../store/types";
import { failureText } from "../../shared/failures";
import { reportAsync } from "../../shared/feedback";

export const folderPromptEnv = signal<string | null>(null);
export const projectPrompt = signal<"add" | "clone" | "new" | null>(null);
export const projectPromptEnv = signal(LOCAL);

function openProjectPrompt(kind: "add" | "clone" | "new", envId: string) {
  projectPromptEnv.set(envId);
  projectPrompt.set(kind);
}

export const addProjectIn = (envId: string) => openProjectPrompt("add", envId);
export const openAddProject = () => addProjectIn(defaultEnvId());
export const openCloneProject = () => openProjectPrompt("clone", defaultEnvId());
export const openNewProject = () => openProjectPrompt("new", defaultEnvId());

export function folderFailure(code: FailureCode | null | undefined): string {
  if (code === "invalidParams") return t("failure.invalidFolder");
  if (code === "notFound") return t("failure.folderNotFound");
  if (code === "alreadyExists") return t("failure.workspaceExists");
  return failureText(code);
}

export function pickProject(envId: string = defaultEnvId()) {
  if (platform.os === "web" || envId !== LOCAL) {
    folderPromptEnv.set(envId);
    return;
  }
  reportAsync(
    addProject(t("new.pickFolder")).then((result) => result ?? { ok: true }),
    folderFailure,
  );
}

export function openFolderPath(path: string): Promise<ActionResult> {
  return addProjectAt(path.trim(), folderPromptEnv() ?? defaultEnvId());
}
