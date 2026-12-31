import { corner } from "../../ui/control";
import { outputLinks, WebLinks } from "../thread/WebLinks";
import { Clipboard, effect, platform, signal, untracked, View, type Point } from "nsh";
import { t } from "nsh/i18n";
import type { MenuItem as NativeMenuItem } from "nsh/desktop";
import { latest, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { terminalFeed, terminalResize, terminalWrite } from "../../store/terminal";
import { launcherBlocked, reopenTerminal } from "./actions";
import { Button } from "../../ui/Button";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Terminal } from "../../ui/Terminal";
import { Txt } from "../../ui/Txt";
import { copyText } from "../../shared/feedback";
import { noticeFailed } from "../../shared/notices";
import { AddItems, nativeAddItems, recordActions, SelectionMenu } from "./SelectionMenu";
import { terminalRecord, type SelectionRecord } from "./selection";
import { trackSelection } from "./selectionState";
import type { TerminalPane } from "./tabs";

type Exit = { code: number | null };

function TerminalItems(props: {
  text: string; record: () => SelectionRecord | null; closed: boolean; copyAll: () => void; paste: () => void; clear: () => void;
}) {
  const text = untracked(() => props.text);
  const paste = () => <MenuItem icon="paste" label={t("terminal.paste")} testID="terminal-paste" disabled={props.closed} onSelect={props.paste} />;
  return (
    <>
      <If when={text} else={
        <>
          {paste()}
          <MenuItem icon="copy" label={t("terminal.copyAll")} testID="terminal-copy" onSelect={props.copyAll} />
        </>
      }>
        <MenuItem icon="copy" label={t("thread.copy")} testID="terminal-copy-selection" onSelect={() => copyText(text, "text")} />
        {paste()}
        <MenuSeparator />
        <AddItems {...recordActions(props.record)} testID="terminal" />
        <MenuSeparator />
      </If>
      <MenuItem icon="clear" label={t("terminal.clear")} testID="terminal-clear" onSelect={props.clear} />
    </>
  );
}

export function TerminalPanel(props: { envId: string; threadId: string; pane: TerminalPane; terminalNumber: number; active: boolean }) {
  const exit = signal<Exit | null>(null);
  const place = signal<{ width: number; height: number } | undefined>(undefined);
  const selection = signal<SelectionRecord | null>(null);
  const picked = signal("");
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
  trackSelection(() => props.pane.id, selection);

  const select = (text: string, start?: number | null) => {
    const fresh = selectionTurn();
    selection.set(null);
    picked.set(text);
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
      const id = terminalId();
      if (!fresh() || !id) return;
      const record = terminalRecord(id, props.terminalNumber, text, snapshot, start);
      selection.set(record);
      actionSelection.set(record);
    }).catch(() => {});
  };
  const resetSelection = () => {
    selectionTurn();
    actionPress = null;
    selection.set(null);
    picked.set("");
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
  watch(() => props.active, (active) => { if (!active) resetSelection(); });
  let size: { cols: number; rows: number } | null = null;
  let running: string | null = null;
  const terminalId = () => props.pane.terminalId;

  const urls = signal<string[]>([]);
  let tail = "";
  const feed = terminalFeed(() => props.active ? terminalId() : null, {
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
      if (id !== running) exit.set(null);
      running = id;
      if (size) void terminalResize(id, size.cols, size.rows, props.envId);
    },
  }, props.envId);

  effect(() => {
    const view = feed.view();
    if (props.active && view && exit() === null) view.focus();
  });

  const send = (data: string) => {
    if (exit() !== null) return;
    const pane = props.pane;
    if (pane.terminalId === null) pane.write(data);
    else void terminalWrite(pane.terminalId, data, props.envId);
  };

  const resize = (cols: number, rows: number) => {
    if (!untracked(() => props.active)) return;
    size = { cols, rows };
    const id = terminalId();
    if (id && exit() === null) void terminalResize(id, cols, rows, props.envId);
  };

  const copyAll = () => {
    feed.view()?.text().then((text) => copyText(text, "output")).catch(() => noticeFailed(() => t("notice.copyFailed")));
  };

  const paste = () => {
    Clipboard.readText()
      .then((text) => {
        if (text) send(text);
      })
      .catch(() => noticeFailed(() => t("notice.pasteFailed")));
  };

  const clear = () => {
    resetSelection();
    feed.view()?.reset();
    send("\u000c");
  };

  const nativeSelectionMenu = (): NativeMenuItem[] => {
    const record = selection();
    return [
      { label: t("terminal.paste"), onSelect: paste, disabled: exit() !== null },
      { type: "separator" },
      ...nativeAddItems(recordActions(() => record)),
      { type: "separator" },
      { label: t("terminal.clear"), onSelect: clear },
    ];
  };

  const terminal = () => (
    <View
      class="min-h-0 min-w-0 flex-1 flex-col"
      selectable
      selectionMenu={web ? undefined : nativeSelectionMenu()}
      onMouseUp={web ? ({ button, position }) => {
        if (button === "right") openContextAt(position);
      } : undefined}
      onContextMenu={web ? ({ position }) => openContextAt(position) : undefined}
      onSelectionChange={({ text, start, dragging }) => select(dragging ? "" : text, start)}
    >
      <Terminal label={t("terminal.label")} testID={props.active ? "terminal-view" : undefined} terminalRef={feed.ref} onData={send} onResize={resize} />
    </View>
  );

  return (
    <View
      testID={props.active ? "terminal-panel" : undefined}
      class="flex-col bg-background"
      classList={{ "min-h-0 min-w-0 flex-1": props.active, relative: web && props.active, "pointer-events-none absolute bottom-0 left-0 opacity-0": !props.active }}
      style={props.active ? undefined : place()}
      accessibilityElementsHidden={!props.active}
      importantForAccessibility={props.active ? "auto" : "no-hide-descendants"}
      onLayout={({ bounds }) => { if (untracked(() => props.active)) place.set({ width: bounds.size.width, height: bounds.size.height }); }}
    >
      <WebLinks prefix="terminal" thread={props} urls={urls()} />
      {web ? terminal() : undefined}
      <ContextMenu
        area
        open={web ? webMenuOpen() : undefined}
        anchorPoint={web ? webMenuPoint() : undefined}
        onOpenChange={changeContextMenu}
        trigger={web ? undefined : terminal()}
      >
        <TerminalItems text={picked()} record={contextSelection} closed={exit() !== null} copyAll={copyAll} paste={paste} clear={clear} />
      </ContextMenu>
      <If when={!!actionSelection()}>
        <View
          class={`absolute right-2.5 top-2 bg-raised ${corner.compact}`}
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
            trigger={<MenuIconTrigger icon="chat" size="small" label={selectionLabel()} testID="terminal-selection-actions" />}
          >
            <SelectionMenu record={actionSelection} testID="terminal-selection" />
          </Menu>
        </View>
      </If>
      <If when={exit()}>
        {(ended) => (
          <View testID="terminal-exited" class="shrink-0 flex-row items-center gap-3 border-t border-line-1 py-2 pl-4 pr-2.5">
            <Txt size="small" tone="3" grow>
              {ended().code === null ? t("terminal.ended") : t("terminal.exited", { code: String(ended().code) })}
            </Txt>
            <Button label={t("terminal.reopen")} variant="outline" icon="refresh" disabled={!!launcherBlocked("terminal")} testID="terminal-reopen" onPress={reopenTerminal} />
          </View>
        )}
      </If>
    </View>
  );
}
