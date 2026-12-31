import { View } from "nsh";
import { t } from "nsh/i18n";
import { threadTitle } from "../../../shared/names";
import { threadOf } from "../../../store/session";
import { corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { focusRing } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { openChat } from "./Said";

export function Asker(props: { threadId: string }) {
  const scope = ThreadScopeContext();
  const chat = () => threadOf(props.threadId, scope.envId() ?? undefined);
  return (
    <If when={chat()}>
      {(asker) => (
        <View class="flex-row">
          <View role="button" focusable accessibilityLabel={t("workstream.ask.from", { chat: threadTitle(asker()) })} testID={scopedTestId(scope, "ask-from")}
            class={`group min-w-0 shrink flex-row items-center gap-1.5 ${corner.glyph} ${focusRing}`} onPress={() => openChat(scope.thread(), asker().threadId, asker().envId)}>
            <Icon name="chat" size={14} tone="3" hoverTone="1" />
            <Txt size="small" tone="3" hoverTone="1" lines={1} shrink>{threadTitle(asker())}</Txt>
          </View>
        </View>
      )}
    </If>
  );
}
