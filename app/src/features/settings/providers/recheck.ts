import { computed, lifecycle } from "nsh";
import { watch } from "../../../lib/reactive";
import { hasPermission, isOnline } from "../../../store/session";
import { checkAgentSetup } from "../../../store/settings";

export function recheckAgents(envId: () => string): void {
  const reachable = computed(() => lifecycle() === "active" && isOnline(envId()) && hasPermission(envId(), "providersManage") ? envId() : undefined);
  watch(reachable, (id) => {
    if (id) void checkAgentSetup(id).catch(() => undefined);
  });
}
