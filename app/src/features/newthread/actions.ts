import { platform, signal } from "nsh";
import { LOCAL, workEnvId } from "../../store/session";
import type { FailureCode } from "../../store/types";
import { failureText } from "../../shared/failures";
import { t } from "nsh/i18n";

export type ProjectSource = "folder" | "clone" | "blank";

export type ProjectTarget = {
  envId: string;
  source: ProjectSource;
  repository?: string;
  checkout?: { key: string; name: string };
  destinations?: readonly string[];
  startsWork?: boolean;
  onReady?: (projectId: string, envId: string) => void;
};

export const addProjectTarget = signal<ProjectTarget | null>(null);

export const addProjectIn = (envId: string, source: ProjectSource = "folder") => addProjectTarget.set({ envId, source });
export const startProjectIn = (envId: string) => addProjectTarget.set({ envId, source: "folder", startsWork: true });

export const openAddProject = (source: ProjectSource = "folder") => addProjectIn(workEnvId(), source);

export function folderFailure(code: FailureCode | null | undefined): string {
  if (code === "invalidParams") return t("failure.invalidFolder");
  if (code === "notFound") return t("failure.folderNotFound");
  if (code === "alreadyExists") return t("failure.workspaceExists");
  return failureText(code);
}

export const choosesFolderNatively = (envId: string) => platform.os !== "web" && envId === LOCAL;
