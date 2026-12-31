import { signal } from "nsh";
import type { TerminalRef } from "../ui/Terminal";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";

const DEFAULT_COLS = 120;
const DEFAULT_ROWS = 30;

export const terminalOpen = (threadId: string, cols: number, rows: number, envId: string) => Client.terminalOpen(envId, threadId, cols, rows);
export const openTerminal = (threadId: string, envId: string) => terminalOpen(threadId, DEFAULT_COLS, DEFAULT_ROWS, envId);
export const terminalList = (threadId: string, envId: string) => Client.terminalList(envId, threadId);
export const terminalWrite = (id: string, data: string, envId: string) => Client.terminalWrite(envId, id, data);
export const terminalResize = (id: string, cols: number, rows: number, envId: string) => Client.terminalResize(envId, id, cols, rows);
export const terminalClose = (id: string, envId: string) => Client.terminalClose(envId, id);

export function pendingTerminalInput(envId: string) {
  let input = "";
  return {
    write(text: string) { input += text; },
    flush(id: string) {
      const text = input;
      input = "";
      return text ? terminalWrite(id, text, envId) : undefined;
    },
  };
}

function terminalAttach(
  id: string,
  onData: (data: string, reset: boolean) => void,
  onExit: (code: number | null) => void,
  envId: string,
): () => void {
  const stop = Client.onTerminal(envId, id, (chunk) => {
    if (chunk.kind === "exit") onExit(chunk.code ?? null);
    else onData(chunk.data, chunk.kind === "reset");
  });
  void Client.terminalAttach(envId, id);
  return () => {
    stop();
    void Client.terminalDetach(envId, id);
  };
}

export type TerminalFeedOptions = {
  onExit: (code: number | null) => void;
  onAttach?: (id: string) => void;
  onReset?: () => void;
  closeOnDispose?: boolean;
  onOutput?: (text: string, reset: boolean) => void;
};

export type TerminalFeed = {
  ref: (view: TerminalRef) => void;
  view: () => TerminalRef | undefined;
};

export function terminalFeed(id: () => string | null, options: TerminalFeedOptions, envId: string): TerminalFeed {
  const view = signal<TerminalRef | undefined>(undefined);
  let buffered: string[] = [];
  let attached: TerminalRef | undefined;

  const show = (data: string, reset: boolean) => {
    options.onOutput?.(data, reset);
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
    if (!current) return;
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
