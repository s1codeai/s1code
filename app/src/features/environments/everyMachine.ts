import { computed } from "nsh";
import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { environmentName } from "../../shared/names";
import { environments, hasPermission, isInterrupted, isLive, isOnline, settingsIn } from "../../store/session";
import type { ActionResult, SettingsView } from "../../store/types";

type Skip = "offline" | "readOnly" | "outdated";

const skipLabels: Record<Skip, (name: string) => string> = {
  offline: (name) => t("settings.notApplied.offline", { name }),
  readOnly: (name) => t("settings.notApplied.readOnly", { name }),
  outdated: (name) => t("settings.notApplied.outdated", { name }),
};

type Plain = string | number | boolean | null | undefined;

export function agreed<V extends Plain>(values: V[]): { mixed: boolean; value: V | undefined } {
  const mixed = new Set(values.map((value) => value ?? null)).size > 1;
  return { mixed, value: mixed ? undefined : values[0] };
}

export function ruleForEveryMachine(supports: (envId: string) => boolean = () => true) {
  const skipOf = (envId: string): Skip | undefined => {
    if (!isOnline(envId)) return "offline";
    if (!hasPermission(envId, "settingsWrite")) return "readOnly";
    return supports(envId) ? undefined : "outdated";
  };
  const known = computed(() => environments().filter((env) => env.enabled));
  const machines = computed(() => known().map((env) => env.envId).filter((envId) => !skipOf(envId)));
  const skipped = () => known().flatMap((env) => {
    const skip = skipOf(env.envId);
    if (!skip || (skip === "offline" && !isInterrupted(env.envId))) return [];
    return [skipLabels[skip](environmentName(env))];
  });
  return {
    machines,
    outdated: () => known().length === 1 && known().every((env) => skipOf(env.envId) === "outdated"),
    writable: () => isLive() && machines().length > 0,
    note: () => known().length > 1 && skipped().length > 0 ? t("settings.notApplied", { machines: joinParts(skipped()) }) : undefined,
    value<V extends Plain>(read: (settings: SettingsView) => V) {
      const readable = machines().length > 0 ? machines() : known().map((env) => env.envId).filter(supports);
      return agreed(readable.map((envId) => read(settingsIn(envId))));
    },
    async save(write: (envId: string) => Promise<ActionResult>, targets = machines()): Promise<ActionResult> {
      const results = await Promise.all(targets.map(write));
      return results.find((result) => !result.ok) ?? { ok: true };
    },
  };
}
