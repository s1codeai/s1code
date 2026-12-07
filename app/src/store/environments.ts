import { Client } from "s1-native";
import type { ActionResult, PairingPreview } from "./types";

export const previewPairing = (link: string): Promise<PairingPreview> => Client.pairEnvironment(link.trim());
export const confirmPairing = (attemptId: string, deviceName: string): Promise<ActionResult> =>
  Client.confirmPairing(attemptId, deviceName.trim());
export const cancelPairing = (attemptId: string) => Client.cancelPairing(attemptId);
export const retryEnvironment = (envId: string): ActionResult => Client.retryEnvironment(envId);
export const forgetEnvironment = (envId: string): Promise<ActionResult> => Client.forgetEnvironment(envId);
