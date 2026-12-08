import { connectDefaults } from "../store/settings";
import { json, persisted } from "../lib/persisted";

export type ConnectConfig = { relay: string; clerk: string; clientId: string };

const builtIn: ConnectConfig = connectDefaults();

function readConfig(data: unknown): ConnectConfig | undefined {
  if (typeof data !== "object" || data === null) return undefined;
  const { relay, clerk, clientId } = data as Record<string, unknown>;
  if (typeof relay !== "string" || typeof clerk !== "string" || typeof clientId !== "string") return undefined;
  return { relay, clerk, clientId };
}

const override = persisted<ConnectConfig | null>("connect-config", null, json(readConfig, null));

export const connectConfig = (): ConnectConfig => override() ?? builtIn;
export const connectConfigured = () => {
  const config = connectConfig();
  return config.relay !== "" && config.clerk !== "" && config.clientId !== "";
};
