import { Client } from "s1-native";
import { LOCAL, onLocalConnectionChanged } from "./session";

const DEFAULT_COLS = 120;
const DEFAULT_ROWS = 30;

export const terminalOpen = (threadId: string, cols: number, rows: number, envId: string = LOCAL) => Client.terminalOpen(envId, threadId, cols, rows);
export const openTerminal = (threadId: string) => terminalOpen(threadId, DEFAULT_COLS, DEFAULT_ROWS);
export const terminalList = (threadId: string, envId: string = LOCAL) => Client.terminalList(envId, threadId);
export const terminalWrite = (id: string, data: string, envId: string = LOCAL) => Client.terminalWrite(envId, id, data);
export const terminalResize = (id: string, cols: number, rows: number, envId: string = LOCAL) => Client.terminalResize(envId, id, cols, rows);
export const terminalClose = (id: string, envId: string = LOCAL) => Client.terminalClose(envId, id);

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
