import { signal } from "nsh";
import { t } from "nsh/i18n";
import { askConfirm } from "../../shared/confirm";
import { report, reportAsync } from "../../shared/feedback";
import { environmentName } from "../../shared/names";
import { forgetEnvironment, retryEnvironment } from "../../store/environments";
import type { EnvironmentView } from "../../store/types";

export const pairDialogOpen = signal(false);

export function openPairDialog() {
  pairDialogOpen.set(true);
}

export function retry(env: EnvironmentView) {
  report(retryEnvironment(env.envId));
}

export async function forget(env: EnvironmentView) {
  const name = environmentName(env);
  const accepted = await askConfirm({
    title: t("remote.forget.title"),
    target: { icon: "cloud", name },
    body: t("remote.forget.body"),
    action: t("remote.forget.action"),
    destructive: true,
  });
  if (accepted) reportAsync(forgetEnvironment(env.envId));
}
