import { View } from "nsh";
import { t } from "nsh/i18n";
import { agents, item, openThread } from "../../store/client";
import { MessageText, type MessagePart } from "../../ui/MessageText";
import { Txt } from "../../ui/Txt";
import { messageSegments, type MessageSegment } from "../composer/richDraft";

function part(segment: MessageSegment): MessagePart {
  if (segment.kind === "thread") {
    const threadId = segment.threadId;
    return { kind: "mention", mention: "thread", label: segment.title, copyText: segment.text, onPress: () => openThread(threadId) };
  }
  if (segment.kind === "model") {
    const agent = agents().find((candidate) => candidate.agentId === segment.agentId);
    const model = agent?.models.find((candidate) => candidate.modelId === segment.modelId);
    if (agent && model) return { kind: "mention", mention: "model", label: model.name, copyText: segment.text, agentKind: agent.kind };
  }
  return { kind: "text", text: segment.text };
}

export function messageParts(text: string): MessagePart[] {
  return messageSegments(text).map(part);
}

export function Bubble(props: { itemId: string }) {
  const value = () => item(props.itemId);
  const parts = () => messageParts(value()?.text ?? "");
  return (
    <View class="w-full items-end gap-1">
      <If when={value()?.delegatedBy}>
        {(agent) => (
          <Txt size="small" tone="4">
            {t("thread.delegatedBy", { agent: agent() })}
          </Txt>
        )}
      </If>
      <If when={(value()?.text ?? "").length > 0}>
        <View testID={`bubble-${props.itemId}`} class="max-w-[86%] rounded-(--radius-bubble) bg-bubble px-3 py-2">
          <MessageText parts={parts()} testID={`bubble-text-${props.itemId}`} />
        </View>
      </If>
      <If when={(value()?.attachments.length ?? 0) > 0}>
        <View class="max-w-[86%] flex-row flex-wrap justify-end gap-1.5" testID={`attachments-${props.itemId}`}>
          <Each of={value()?.attachments ?? []} key="index">
            {(attachment) => (
              <View class="h-7 flex-row items-center gap-1.5 rounded-full border border-line-2 bg-raised px-3">
                <Txt size="small" tone="4">
                  {attachment().kind === "image" ? t("attachment.image") : t("attachment.file")}
                </Txt>
                <Txt size="small" lines={1} shrink>
                  {attachment().name}
                </Txt>
              </View>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}
