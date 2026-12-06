import { t } from "nsh/i18n";
import type { ActionResult } from "../../store/types";
import { showToast } from "../../ui/Toast";
import { persist } from "../../shared/feedback";

export function saveSetting(pending: Promise<ActionResult | void>) {
  persist(pending, () => showToast(() => t("settings.saved")));
}
