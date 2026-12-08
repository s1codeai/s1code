import { signal } from "nsh";
import type { TerminalRef } from "../ui/Terminal";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import { LOCAL, onLocalConnectionChanged } from "./session";

const DEFAULT_COLS = 120;
const DEFAULT_ROWS = 30;

export const terminalOpen = (threadId: string, cols: number, rows: number, envId: string = LOCAL) => Client.terminalOpen(envId, threadId, cols, rows);
export const openTerminal = (threadId: string, envId: string = LOCAL) => terminalOpen(threadId, DEFAULT_COLS, DEFAULT_ROWS, envId);
export const terminalList = (threadId: string, envId: string = LOCAL) => Client.terminalList(envId, threadId);
export const terminalWrite = (id: string, data: string, envId: string = LOCAL) => Client.terminalWrite(envId, id, data);
export const terminalResize = (id: string, cols: number, rows: number, envId: string = LOCAL) => Client.terminalResize(envId, id, cols, rows);
export const terminalClose = (id: string, envId: string = LOCAL) => Client.terminalClose(envId, id);

function terminalAttach(
  id: string,
  onData: (data: string, reset: boolean) => void,
  onExit: (code: number | null) => void,
  envId: string = LOCAL,
): () => void {
  const stop = Client.onTerminal(envId, id, (chunk) => {
    if (chunk.kind === "exit") onExit(chunk.code ?? null);
    else onData(chunk.data, chunk.kind === "reset");
  });
  const off = envId === LOCAL
    ? onLocalConnectionChanged((connection) => {
      if (connection === "online") void Client.terminalAttach(envId, id);
    })
    : () => {};
  void Client.terminalAttach(envId, id);
  return () => {
    off();
    stop();
    void Client.terminalDetach(envId, id);
  };
}

export type TerminalFeedOptions = {
  onExit: (code: number | null) => void;
  onAttach?: (id: string) => void;
  onReset?: () => void;
  closeOnDispose?: boolean;
};

export type TerminalFeed = {
  ref: (view: TerminalRef) => void;
  view: () => TerminalRef | undefined;
};

export function terminalFeed(id: () => string, options: TerminalFeedOptions, envId: string = LOCAL): TerminalFeed {
  const view = signal<TerminalRef | undefined>(undefined);
  let buffered: string[] = [];
  let attached: TerminalRef | undefined;

  const show = (data: string, reset: boolean) => {
    if (!attached) {
      if (reset) buffered = [];
      buffered.push(data);
      return;
    }
    if (reset) {
      options.onReset?.();
      attached.reset();
    }
    if (data) attached.write(data);
  };

  watch(id, (current) => {
    options.onAttach?.(current);
    const stop = terminalAttach(current, show, options.onExit, envId);
    return () => {
      stop();
      if (options.closeOnDispose) void terminalClose(current, envId);
    };
  });

  return {
    ref(next) {
      attached = next;
      const queued = buffered;
      buffered = [];
      for (const data of queued) next.write(data);
      view.set(next);
    },
    view: () => view(),
  };
}
