import { outputLinks, WebLinks } from "../thread/WebLinks";
import { Clipboard, effect, platform, signal, View, type Point } from "nsh";
import { t } from "nsh/i18n";
import type { MenuItem as NativeMenuItem } from "nsh/desktop";
import { latest, task } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { openTerminal, terminalFeed, terminalResize, terminalWrite } from "../../store/terminal";
import type { TerminalView } from "../../store/types";
import { Button } from "../../ui/Button";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Terminal } from "../../ui/Terminal";
import { Txt } from "../../ui/Txt";
import { copyFailed, copyText, report } from "../../shared/feedback";
import { showToast } from "../../ui/Toast";
import { SelectionMenu, selectionActions } from "./SelectionMenu";
import { terminalRecord, type SelectionRecord } from "./selection";
import { trackSelection } from "./selectionState";

type Exit = { code: number | null };

export function TerminalPanel(props: { envId: string; threadId: string; terminalId: string; terminalNumber: number; onReopen?: (terminal: TerminalView) => void }) {
  const replaced = signal<{ from: string; to: string } | null>(null);
  const exit = signal<Exit | null>(null);
  const selection = signal<SelectionRecord | null>(null);
  const actionSelection = signal<SelectionRecord | null>(null);
  const contextSelection = signal<SelectionRecord | null>(null);
  const web = platform.os === "web";
  const webMenuOpen = signal(false);
  const webMenuPoint = signal<Point | null>(null);
  const changeContextMenu = (open: boolean) => {
    contextSelection.set(open ? selection() : null);
    if (web) webMenuOpen.set(open);
  };
  const openContextAt = (point: Point) => {
    if (webMenuOpen()) return;
    webMenuPoint.set(point);
    changeContextMenu(true);
  };
  const selectionLabel = () => t("context.selectionActions");
  const selectionTurn = latest();
  const clearFrame = pending();
  const pressFrame = pending();
  let actionPress: { openedMenu: boolean } | null = null;
  trackSelection(() => `term:${props.terminalId}`, selection);

  const select = (text: string, start?: number | null) => {
    const fresh = selectionTurn();
    selection.set(null);
    if (!text) {
      const clearAction = () => {
        if (!fresh()) return;
        if (!actionPress) actionSelection.set(null);
        else if (actionPress.openedMenu) actionPress = null;
      };
      if (web) clearAction();
      else clearFrame.frame(clearAction);
      return;
    }
    actionPress = null;
    actionSelection.set(null);
    feed.view()?.text().then((snapshot) => {
      if (!fresh()) return;
      const record = terminalRecord(terminalId(), props.terminalNumber, text, snapshot, start);
      selection.set(record);
      actionSelection.set(record);
    }).catch(() => {});
  };
  const resetSelection = () => {
    selectionTurn();
    actionPress = null;
    selection.set(null);
    actionSelection.set(null);
  };
  const startActionPress = () => {
    actionPress = { openedMenu: false };
  };
  const endActionPress = () => {
    const press = actionPress;
    if (!press) return;
    pressFrame.frame(() => {
      if (press !== actionPress || press.openedMenu) return;
      actionPress = null;
      actionSelection.set(selection());
    });
  };
  let size: { cols: number; rows: number } | null = null;

  const terminalId = () => {
    const swap = replaced();
    return swap && swap.from === props.terminalId ? swap.to : props.terminalId;
  };

  const urls = signal<string[]>([]);
  let tail = "";
  const feed = terminalFeed(terminalId, {
    onOutput(data, reset) {
      const text = (reset ? "" : tail) + data;
      const matches = outputLinks(text.slice(-16384));
      tail = text.slice(Math.max(text.lastIndexOf("\n") + 1, text.length - 2048));
      if (reset || matches.length) urls.update((current) =>
        [...new Set([...matches, ...(reset ? [] : current.filter((url) => !matches.some((m) => m.startsWith(url))))])].slice(0, 5));
    },
    onExit: (code) => exit.set({ code }),
    onReset: resetSelection,
    onAttach(id) {
      exit.set(null);
      if (size) void terminalResize(id, size.cols, size.rows, props.envId);
    },
  }, props.envId);

  effect(() => {
    const view = feed.view();
    if (view && exit() === null) view.focus();
  });

  const send = (data: string) => {
    if (exit() !== null) return;
    void terminalWrite(terminalId(), data, props.envId);
  };

  const resize = (cols: number, rows: number) => {
    size = { cols, rows };
    if (exit() === null) void terminalResize(terminalId(), cols, rows, props.envId);
  };

  const copyAll = () => {
    feed.view()?.text().then(copyText).catch(copyFailed);
  };

  const paste = () => {
    Clipboard.readText()
      .then((text) => {
        if (text) send(text);
      })
      .catch(() => showToast(() => t("toast.pasteFailed"), { tone: "error" }));
  };

  const clear = () => {
    resetSelection();
    feed.view()?.reset();
    send("\u000c");
  };

  const nativeSelectionMenu = (): NativeMenuItem[] => {
    const record = selection();
    return [
      ...selectionActions(() => record),
      { type: "separator" },
      { label: t("terminal.copyAll"), onSelect: copyAll },
      { label: t("terminal.paste"), onSelect: paste, disabled: exit() !== null },
      { label: t("terminal.clear"), onSelect: clear },
    ];
  };

  const reopen = task(async () => {
    const opened = await openTerminal(props.threadId, props.envId);
    if (opened.error) {
      report({ ok: false, code: opened.error });
      return;
    }
    resetSelection();
    feed.view()?.reset();
    replaced.set({ from: props.terminalId, to: opened.terminalId });
    props.onReopen?.(opened);
  });

  const terminal = () => (
    <View
      class="min-h-0 min-w-0 flex-1 flex-col"
      selectable
      selectionMenu={web ? undefined : nativeSelectionMenu()}
      onMouseUp={web ? ({ button, position }) => {
        if (button === "right") openContextAt(position);
      } : undefined}
      onContextMenu={web ? ({ position }) => openContextAt(position) : undefined}
      onSelectionChange={({ text, start }) => select(text, start)}
    >
      <Terminal label={t("terminal.label")} testID="terminal-view" terminalRef={feed.ref} onData={send} onResize={resize} />
    </View>
  );

  return (
    <View testID="terminal-panel" class="min-h-0 min-w-0 flex-1 flex-col bg-background" classList={{ relative: web }}>
      <WebLinks prefix="terminal" thread={props} urls={urls()} />
      {web ? terminal() : undefined}
      <ContextMenu
        open={web ? webMenuOpen() : undefined}
        anchorPoint={web ? webMenuPoint() : undefined}
        onOpenChange={changeContextMenu}
        trigger={web ? undefined : terminal()}
      >
        <SelectionMenu record={contextSelection} testID="terminal" />
        <MenuSeparator />
        <MenuItem label={t("terminal.copyAll")} testID="terminal-copy" onSelect={copyAll} />
        <MenuItem label={t("terminal.paste")} testID="terminal-paste" disabled={exit() !== null} onSelect={paste} />
        <MenuSeparator />
        <MenuItem label={t("terminal.clear")} testID="terminal-clear" onSelect={clear} />
      </ContextMenu>
      <If when={!!actionSelection()}>
        <View
          class="absolute right-2 top-2 bg-raised rounded-(--radius-row)"
          onTouchStart={startActionPress}
          onTouchEnd={endActionPress}
          onTouchCancel={endActionPress}
        >
          <Menu
            align="end"
            label={selectionLabel()}
            onOpenChange={(open) => {
              if (open && actionPress) actionPress.openedMenu = true;
              if (!open) {
                actionPress = null;
                actionSelection.set(selection());
              }
            }}
            trigger={<MenuIconTrigger icon="chat" label={selectionLabel()} testID="terminal-selection-actions" />}
          >
            <SelectionMenu record={actionSelection} testID="terminal-selection" />
          </Menu>
        </View>
      </If>
      <If when={exit()}>
        {(ended) => (
          <View testID="terminal-exited" class="shrink-0 flex-row items-center gap-3 border-t border-line-1 px-3 py-2">
            <Txt size="small" tone="3" grow>
              {ended().code === null ? t("terminal.ended") : t("terminal.exited", { code: String(ended().code) })}
            </Txt>
            <Button label={t("terminal.reopen")} variant="outline" icon="refresh" busy={reopen.busy()} testID="terminal-reopen" onPress={() => void reopen()} />
          </View>
        )}
      </If>
    </View>
  );
}
