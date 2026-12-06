import { t } from "nsh/i18n";
import type { ActionResult } from "../../store/client";
import { showToast } from "../../ui/Toast";
import { persist } from "../shell/feedback";

export function saveSetting(pending: Promise<ActionResult | void>) {
  persist(pending, () => showToast(() => t("settings.saved")));
}
