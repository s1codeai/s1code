import { Overlay, signal, View, type Bounds, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { currentThread } from "../../store/selection";
import { Button } from "../../ui/Button";
import { ResultContext, ResultSource } from "../../ui/Result";
import { floating } from "../../ui/styles";
import { isSideChat, launcherBlocked, sideChatTarget } from "../workbench/actions";
import { appendQuote, selectionTitle } from "./ThreadResults";
import { scopedTestId, ThreadScopeContext } from "./scope";

type Picked = { text: string; bounds: Bounds };
type SelectionEvent = { text: string; bounds?: Bounds; dragging: boolean };

function SelectionBar(props: { bounds: Bounds; onPressOutside: () => void; onCancel: () => void; children: JSX.Element }) {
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
          <Overlay anchor={anchor()} placement="top" align="start" offset={6} margin={8} closing={away()}
            onPosition={() => void follow()} onPressOutside={props.onPressOutside} onCancel={props.onCancel}>
            <View classList={{ "invisible pointer-events-none": away() }}>{props.children}</View>
          </Overlay>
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
  let area: ViewRef | undefined;
  let overBar = false;
  let selected = false;
  const close = () => {
    overBar = false;
    picked.set(null);
  };
  const done = () => {
    close();
    area?.clearSelection();
  };
  const select = (event: SelectionEvent) => {
    selected = !event.dragging && event.text.trim().length > 0;
    if (selected && event.bounds) picked.set({ text: event.text, bounds: event.bounds });
    else if (!overBar) picked.set(null);
  };
  const leaveBar = () => {
    if (selected) overBar = false;
    else close();
  };
  const quote = (text: string) => ({ itemId: source(), title: selectionTitle(text), value: text, format: "text" as const });
  const toChat = () => {
    const value = picked();
    if (value) host?.quote?.(quote(value.text));
    done();
  };
  const toSide = async () => {
    const value = picked();
    done();
    if (!value) return;
    const parent = scope.threadId() ?? undefined;
    const target = await sideChatTarget();
    if (target) appendQuote(target, { ...quote(value.text), threadId: parent });
  };
  const sideAllowed = () => !isSideChat(currentThread()) && scope.role === "main";
  return (
    <View
      ref={(view) => { area = view; }}
      selectable
      class="relative w-full"
      onSelectionChange={select}
    >
      {props.children}
      <If when={host?.quote ? picked() : null}>
        {(value) => (
          <SelectionBar bounds={value().bounds} onPressOutside={close} onCancel={done}>
            <View testID={scopedTestId(scope, "selection-bar")} onMouseEnter={() => { overBar = true; }} onMouseLeave={leaveBar}
              class={`flex-row items-center gap-0.5 rounded-(--radius-box) p-0.5 shadow-md ${floating}`}>
              <Button variant="ghost" size="small" label={t("files.addToChat")} testID={scopedTestId(scope, "selection-add-to-chat")} onPress={toChat} />
              <If when={sideAllowed()}>
                <Button variant="ghost" size="small" label={t("context.addToSideChat")} testID={scopedTestId(scope, "selection-add-to-side-chat")}
                  disabled={launcherBlocked("side") !== null} onPress={() => void toSide()} />
              </If>
            </View>
          </SelectionBar>
        )}
      </If>
    </View>
  );
}
