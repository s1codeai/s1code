import { Clipboard, effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { terminalAttach, terminalOpen, terminalResize, terminalWrite, type TerminalView } from "../../store/terminal";
import { Button } from "../../ui/Button";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Terminal, type TerminalRef } from "../../ui/Terminal";
import { Txt } from "../../ui/Txt";
import { copyText, report } from "../shell/feedback";

const DEFAULT_COLS = 120;
const DEFAULT_ROWS = 30;

export async function openTerminal(threadId: string): Promise<TerminalView> {
  return terminalOpen(threadId, DEFAULT_COLS, DEFAULT_ROWS);
}

type Exit = { code: number | null };

export function TerminalPanel(props: { threadId: string; terminalId: string; active: boolean; onReopen?: (terminal: TerminalView) => void }) {
  const replaced = signal<{ from: string; to: string } | null>(null);
  const exit = signal<Exit | null>(null);
  const reopening = signal(false);
  const ready = signal(false);
  let view: TerminalRef | undefined;
  let pending: string[] = [];
  let size: { cols: number; rows: number } | null = null;

  const terminalId = () => {
    const swap = replaced();
    return swap && swap.from === props.terminalId ? swap.to : props.terminalId;
  };

  const show = (data: string, reset: boolean) => {
    if (!view) {
      if (reset) pending = [];
      pending.push(data);
      return;
    }
    if (reset) view.reset();
    if (data) view.write(data);
  };

  effect(() => {
    const id = terminalId();
    exit.set(null);
    if (size) void terminalResize(id, size.cols, size.rows);
    return terminalAttach(id, show, (code) => exit.set({ code }));
  });

  effect(() => {
    if (props.active && ready() && exit() === null) view?.focus();
  });

  const attachView = (ref: TerminalRef) => {
    view = ref;
    const queued = pending;
    pending = [];
    for (const data of queued) ref.write(data);
    ready.set(true);
  };

  const send = (data: string) => {
    if (exit() !== null) return;
    void terminalWrite(terminalId(), data);
  };

  const resize = (cols: number, rows: number) => {
    size = { cols, rows };
    if (exit() === null) void terminalResize(terminalId(), cols, rows);
  };

  const copyAll = () => {
    view?.text().then(copyText).catch(() => copyText(""));
  };

  const paste = () => {
    Clipboard.readText()
      .then((text) => {
        if (text) send(text);
      })
      .catch(() => {});
  };

  const clear = () => {
    view?.reset();
    send("\u000c");
  };

  const reopen = async () => {
    if (reopening()) return;
    reopening.set(true);
    try {
      const opened = await openTerminal(props.threadId);
      if (opened.error) {
        report({ ok: false, code: opened.error });
        return;
      }
      view?.reset();
      replaced.set({ from: props.terminalId, to: opened.terminalId });
      props.onReopen?.(opened);
    } finally {
      reopening.set(false);
    }
  };

  return (
    <View testID="terminal-panel" class="min-h-0 min-w-0 flex-1 flex-col bg-background">
      <ContextMenu
        trigger={
          <View class="min-h-0 min-w-0 flex-1 flex-col">
            <Terminal label={t("terminal.label")} testID="terminal-view" terminalRef={attachView} onData={send} onResize={resize} />
          </View>
        }
      >
        <MenuItem label={t("terminal.copyAll")} testID="terminal-copy" onSelect={copyAll} />
        <MenuItem label={t("terminal.paste")} testID="terminal-paste" disabled={exit() !== null} onSelect={paste} />
        <MenuSeparator />
        <MenuItem label={t("terminal.clear")} testID="terminal-clear" onSelect={clear} />
      </ContextMenu>
      <If when={exit()}>
        {(ended) => (
          <View testID="terminal-exited" class="shrink-0 flex-row items-center gap-3 border-t border-line-1 px-3 py-2">
            <Txt size="small" tone="3" grow>
              {ended().code === null ? t("terminal.ended") : t("terminal.exited", { code: String(ended().code) })}
            </Txt>
            <Button label={t("terminal.reopen")} variant="outline" icon="refresh" busy={reopening()} testID="terminal-reopen" onPress={() => void reopen()} />
          </View>
        )}
      </If>
    </View>
  );
}
