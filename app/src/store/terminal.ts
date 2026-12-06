import { Client, type ActionResult, type TerminalListView, type TerminalView } from "s1-native";
import { LOCAL, onLocalConnectionChanged } from "./client";

export type { TerminalListView, TerminalView } from "s1-native";

export function terminalSupported(): boolean {
  return true;
}

export async function terminalOpen(threadId: string, cols: number, rows: number, envId: string = LOCAL): Promise<TerminalView> {
  return Client.terminalOpen(envId, threadId, cols, rows);
}

export const providerLogin = (instanceId: string) => Client.providerLogin(LOCAL, instanceId);

export async function terminalList(threadId: string, envId: string = LOCAL): Promise<TerminalListView> {
  return Client.terminalList(envId, threadId);
}

export async function terminalWrite(id: string, data: string, envId: string = LOCAL): Promise<ActionResult> {
  return Client.terminalWrite(envId, id, data);
}

export async function terminalResize(id: string, cols: number, rows: number, envId: string = LOCAL): Promise<ActionResult> {
  return Client.terminalResize(envId, id, cols, rows);
}

export async function terminalClose(id: string, envId: string = LOCAL): Promise<ActionResult> {
  return Client.terminalClose(envId, id);
}

export function terminalAttach(
  id: string,
  onData: (data: string, reset: boolean) => void,
  onExit: (code: number | null) => void,
  envId: string = LOCAL,
): () => void {
  const stop = Client.onTerminal(envId, id, (chunk) => {
    if (chunk.kind === "exit") onExit(chunk.code ?? null);
    else onData(chunk.data, chunk.kind === "reset");
  });
  const off = onLocalConnectionChanged((connection) => {
    if (connection === "online") void Client.terminalAttach(envId, id);
  });
  void Client.terminalAttach(envId, id);
  return () => {
    off();
    stop();
    void Client.terminalDetach(envId, id);
  };
}
