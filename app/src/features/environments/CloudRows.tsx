import { resource, signal } from "nsh";
import { listConnectEnvironments } from "../../store/connect";
import { environments } from "../../store/session";
import type { ConnectEnvironmentView } from "../../store/types";
import { settingText } from "../settings/rows";
import { signedIn } from "./accountState";

const revision = signal(0);

export const refreshCloudEnvironments = () => revision.update((value) => value + 1);

export const cloudEntry = (env: ConnectEnvironmentView) => settingText("connect.title", { scope: env.envId, label: env.label });

export function useCloudEnvironments() {
  const list = resource(() => (signedIn() ? revision() : null), (current) => (current === null ? Promise.resolve(null) : listConnectEnvironments()));
  const loaded = () => (list.loading() ? undefined : list() ?? undefined);
  const notAdded = () => {
    const saved = new Set(environments().map((env) => env.envId));
    return (loaded()?.environments ?? []).filter((env) => !env.currentHost && !env.paired && !saved.has(env.envId));
  };
  const settled = () => !signedIn() || (loaded() !== undefined && !loaded()?.error);
  return { loaded, notAdded, settled };
}
