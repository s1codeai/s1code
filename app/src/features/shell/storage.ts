import { restoreLocale } from "../../i18n/locale";
import { restorePersisted } from "../../lib/persisted";
import { restoreDrafts } from "../../shared/drafts";
import { initAppUpdater } from "../../store/updates";
import { restoreTheme } from "../../ui/appearance";
import { prefs, restorePrefs } from "../settings/prefs";
import { restoreSeen } from "../sidebar/view";
import { announceUpgrade, runFailures } from "../updates/results";

export async function restoreClientStorage(stage: "launch" | "workspace") {
  await Promise.all([
    restoreLocale(), restoreTheme(), restorePersisted(), restoreSeen(),
    stage === "launch" ? restoreDrafts() : undefined,
  ]);
  if (await restorePrefs()) {
    void initAppUpdater(prefs().updateChannel, { upgraded: announceUpgrade, failures: runFailures });
  }
}
