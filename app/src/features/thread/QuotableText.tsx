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

export function QuotableText(props: { children: JSX.Element }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const source = ResultSource();
  const picked = signal<Picked | null>(null);
  let area: ViewRef | undefined;
  const done = () => {
    picked.set(null);
    area?.clearSelection();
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
    const target = await sideChatTarget();
    if (target) appendQuote(target, { ...quote(value.text), itemId: "" });
  };
  const sideAllowed = () => !isSideChat(currentThread()) && scope.role === "main";
  return (
    <View
      ref={(view) => { area = view; }}
      selectable
      class="w-full"
      onSelectionChange={(event) => {
        if (event.dragging || !event.text.trim()) return picked.set(null);
        if (event.pageBounds) picked.set({ text: event.text, bounds: event.pageBounds });
      }}
    >
      {props.children}
      <If when={host?.quote ? picked() : null}>
        {(value) => (
          <Overlay anchor={value().bounds} placement="top" align="start" offset={6} margin={8}
            onPressOutside={() => picked.set(null)} onCancel={done}>
            <View testID={scopedTestId(scope, "selection-bar")} class={`flex-row items-center gap-0.5 rounded-(--radius-box) p-0.5 shadow-md ${floating}`}>
              <Button variant="ghost" size="small" label={t("files.addToChat")} testID={scopedTestId(scope, "selection-add-to-chat")} onPress={toChat} />
              <If when={sideAllowed()}>
                <Button variant="ghost" size="small" label={t("context.addToSideChat")} testID={scopedTestId(scope, "selection-add-to-side-chat")}
                  disabled={launcherBlocked("side") !== null} onPress={() => void toSide()} />
              </If>
            </View>
          </Overlay>
        )}
      </If>
    </View>
  );
}
