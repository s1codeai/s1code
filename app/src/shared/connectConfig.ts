import { json, persisted } from "../lib/persisted";

export type ConnectConfig = { relay: string; clerk: string; clientId: string };

const builtIn: ConnectConfig = {
  relay: "https://relay-dev-owner.s1code.dev",
  clerk: "https://unbiased-raptor-7301.clerk.accounts.dev",
  clientId: "BWKQg36ZPUOToRK4",
};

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
