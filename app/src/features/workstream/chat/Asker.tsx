import { View } from "nsh";
import { t } from "nsh/i18n";
import { threadTitle } from "../../../shared/names";
import { threadOf } from "../../../store/session";
import type { ThreadView } from "../../../store/types";
import { corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { ContextMenu } from "../../../ui/Menu";
import { focusRing } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { threadFailure } from "../../sidebar/view";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { ChatMenu } from "../ChatMenu";
import { openChat } from "./Said";

function AskingChat(props: { project: ThreadView; chat: ThreadView }) {
  const scope = ThreadScopeContext();
  const name = () => (
    <View role="button" focusable accessibilityLabel={t("workstream.ask.from", { chat: threadTitle(props.chat) })} testID={scopedTestId(scope, "ask-from")}
      class={`group min-w-0 shrink flex-row items-center gap-1.5 ${corner.glyph} ${focusRing}`} onPress={() => openChat(props.project, props.chat.threadId, props.chat.envId)}>
      <Icon name="chat" size={14} tone="3" hoverTone="1" />
      <Txt size="small" tone="3" hoverTone="1" lines={1} shrink>{threadTitle(props.chat)}</Txt>
    </View>
  );
  return (
    <View class="flex-row">
      <ContextMenu class="min-w-0 shrink" failure={threadFailure(props.chat)} trigger={name()}><ChatMenu project={props.project} thread={props.chat} /></ContextMenu>
    </View>
  );
}

export function Asker(props: { threadId: string }) {
  const scope = ThreadScopeContext();
  const chat = () => threadOf(props.threadId, scope.envId() ?? undefined);
  return <If when={scope.thread()}>{(project) => <If when={chat()}>{(asking) => <AskingChat project={project()} chat={asking()} />}</If>}</If>;
}
