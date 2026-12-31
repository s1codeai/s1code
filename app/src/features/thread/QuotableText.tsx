import { Overlay, platform, signal, View, type Bounds, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { copyText } from "../../shared/feedback";
import { Button } from "../../ui/Button";
import { menuAtPoint, MenuItem } from "../../ui/Menu";
import { PassivePopover } from "../../ui/Popover";
import { ResultContext, ResultSource, SelectedText, type ResultQuote } from "../../ui/Result";
import { toolbarFrame } from "../../ui/styles";
import { AddItems, nativeAddItems } from "../workbench/SelectionMenu";
import { selectionTitle } from "./quote";
import { scopedTestId, ThreadScopeContext } from "./scope";

type Picked = { text: string; bounds: Bounds };
type SelectionEvent = { text: string; bounds?: Bounds; dragging: boolean };

function SelectionBar(props: { bounds: Bounds; onEscape: () => void; onClose: () => void; children: JSX.Element }) {
  const scope = ThreadScopeContext();
  const mark = signal<ViewRef | undefined>(undefined);
  const away = signal(false);
  const follow = async () => {
    const [text, pane] = await Promise.all([mark()?.measure(), scope.viewport()?.measure()]);
    if (!text || !pane) return;
    const top = text.pagePosition.y - pane.pagePosition.y;
    away.set(top + text.bounds.size.height <= 0 || top >= pane.bounds.size.height);
  };
  return (
    <>
      <View ref={mark.set} class="pointer-events-none absolute"
        style={{ left: props.bounds.origin.x, top: props.bounds.origin.y, width: props.bounds.size.width, height: props.bounds.size.height }} />
      <If when={mark()}>
        {(anchor) => (
          <If when={away()} else={
            <PassivePopover anchor={anchor()} onPosition={() => void follow()} onEscape={props.onEscape} onClose={props.onClose}>
              {props.children}
            </PassivePopover>
          }>
            <Overlay anchor={anchor()} placement="top" closing onPosition={() => void follow()}><View class="size-px" /></Overlay>
          </If>
        )}
      </If>
    </>
  );
}

export function QuotableText(props: { children: JSX.Element }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const source = ResultSource();
  const picked = signal<Picked | null>(null);
  const selected = signal("");
  const context = menuAtPoint();
  let area: ViewRef | undefined;
  let overBar = false;
  const close = () => {
    overBar = false;
    picked.set(null);
  };
  const done = () => {
    close();
    area?.clearSelection();
  };
  const select = (event: SelectionEvent) => {
    const text = event.dragging || !event.text.trim() ? "" : event.text;
    selected.set(text);
    if (text && event.bounds) picked.set({ text, bounds: event.bounds });
    else if (!overBar) picked.set(null);
  };
  const leaveBar = () => {
    if (selected()) overBar = false;
    else close();
  };
  const add = (take: ((quote: ResultQuote) => void) | undefined, text: () => string | undefined) => take && (() => {
    const value = text();
    done();
    if (value) take({ itemId: source(), title: selectionTitle(value), value, format: "text" });
  });
  const adding = (text: () => string | undefined) => ({ chat: add(host?.quote, text), side: add(host?.aside, text) });
  const inBar = () => adding(() => picked()?.text);
  const web = platform.os === "web";
  return (
    <View
      ref={(view) => { area = view; }}
      selectable
      class="relative w-full"
      selectionMenu={web ? undefined : nativeAddItems(adding(selected))}
      onContextMenu={web && selected() ? ({ position }) => context.show(position) : undefined}
      onSelectionChange={select}
    >
      <SelectedText.Provider value={selected}>{props.children}</SelectedText.Provider>
      <If when={host?.quote ? picked() : null}>
        {(value) => (
          <SelectionBar bounds={value().bounds} onEscape={done} onClose={close}>
            <View testID={scopedTestId(scope, "selection-bar")} onMouseEnter={() => { overBar = true; }} onMouseLeave={leaveBar}
              class={`flex-row items-center gap-0.5 shadow-md ${toolbarFrame}`}>
              <Button variant="ghost" size="small" label={t("files.addToChat")} testID={scopedTestId(scope, "selection-add-to-chat")} onPress={() => inBar().chat?.()} />
              <If when={inBar().side}>
                {(run) => <Button variant="ghost" size="small" label={t("context.addToSideChat")} testID={scopedTestId(scope, "selection-add-to-side-chat")} onPress={() => run()()} />}
              </If>
            </View>
          </SelectionBar>
        )}
      </If>
      {context.menu(() => (
        <>
          <MenuItem icon="copy" label={t("thread.copy")} testID="selection-copy" onSelect={() => copyText(selected(), "text")} />
          <AddItems {...adding(selected)} testID="selection-menu" />
        </>
      ))}
    </View>
  );
}
