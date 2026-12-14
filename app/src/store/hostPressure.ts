import { Client } from "s1-native";
import { eachEnvironment, perEnvironment } from "./session";
import type { HostPressureView } from "./types";

const pressures = perEnvironment<HostPressureView>();

eachEnvironment((envId) => {
  const stop = Client.onHostPressure(envId, (pressure) => pressures.put(envId, pressure));
  return () => {
    stop();
    pressures.put(envId, null);
  };
});

export const hostPressures = () => Object.entries(pressures.all()).map(([envId, pressure]) => ({ envId, pressure }));
