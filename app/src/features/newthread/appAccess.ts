import { openUrl, signal, untracked } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { windowFocused } from "../../lib/windowFocus";
import { githubAppAccess } from "../../store/settings";
import type { NoticeChip } from "../../ui/NoticeChips";
import { githubAppInstallUrl } from "../settings/pages/GitHubAppSignIn";
import { logProblem } from "../../lib/problems";

export type AccessCheck = { envId: string; owner: string; repository: string };

const uncovered = signal<Readonly<Record<string, AccessCheck>>>({});

function settle(project: string, target: AccessCheck | null) {
  uncovered.update(({ [project]: _, ...rest }) => (target ? { ...rest, [project]: target } : rest));
}

export async function checkAppAccess(project: string, target: AccessCheck) {
  try {
    const status = await githubAppAccess(target.envId, target.repository);
    settle(project, status === "notCovered" ? target : null);
  } catch (error) {
    logProblem("Could not check GitHub App access", target.repository, error);
  }
}

export function watchAppAccess() {
  watch(windowFocused, (focused) => {
    if (!focused) return;
    for (const [project, target] of Object.entries(untracked(uncovered))) void checkAppAccess(project, target);
  });
}

export function appAccessChip(project: string | undefined): NoticeChip | undefined {
  const target = project ? uncovered()[project] : undefined;
  if (!project || !target) return undefined;
  return {
    id: "app-access",
    state: "action",
    icon: "external",
    label: t("settings.githubApp.accessTitle", { owner: target.owner }),
    tip: t("settings.githubApp.accessDetail", { repository: target.repository }),
    testID: "github-app-access",
    onPress: () => void openUrl(githubAppInstallUrl),
    dismiss: { label: t("common.close"), onPress: () => settle(project, null) },
  };
}
