import { View } from "nsh";
import { t } from "nsh/i18n";
import { openThread } from "../../store/client";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { MessageText, type MessagePart } from "../../ui/MessageText";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { messageSegments, type MessageSegment } from "../composer/richDraft";
import { agentName } from "../shell/names";
import { openFileInWorkbench } from "../shell/state";
import { fileHint, modelReference, threadHint } from "./references";
import { canRewind, isRewinding, rewindTo } from "./rewind";
import { scopedTestId, ThreadScopeContext } from "./scope";

function part(segment: MessageSegment): MessagePart {
  if (segment.kind === "thread") {
    const threadId = segment.threadId;
    return {
      kind: "mention",
      mention: "thread",
      label: segment.title,
      copyText: segment.text,
      hint: threadHint(threadId, segment.title),
      onPress: () => openThread(threadId),
    };
  }
  if (segment.kind === "file") {
    const path = segment.path;
    return { kind: "mention", mention: "file", label: segment.label, copyText: segment.text, hint: fileHint(path), onPress: () => openFileInWorkbench(path) };
  }
  if (segment.kind === "model") {
    const model = modelReference(segment.agentId, segment.modelId);
    if (model) return { kind: "mention", mention: "model", label: model.label, copyText: segment.text, agentKind: model.agentKind, hint: model.hint };
  }
  return { kind: "text", text: segment.text };
}

export function messageParts(text: string): MessagePart[] {
  return messageSegments(text).map(part);
}

export function Bubble(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  const parts = () => messageParts(value()?.text ?? "");
  const pending = () => value()?.status === "pending";
  const rewindable = () => !pending() && canRewind(scope.thread()) && (value()?.turnId ?? "") !== "";
  const busy = () => scope.thread()?.busy === true || isRewinding(scope.threadId() ?? "");
  const rewindLabel = () => (isRewinding(scope.threadId() ?? "") ? t("rewind.inProgress") : t("rewind.entry"));
  const rewind = () => {
    const thread = scope.thread();
    const current = value();
    if (thread && current) void rewindTo(thread, current.turnId, current.text);
  };
  return (
    <View class="group w-full items-end gap-1">
      <If when={value()?.delegatedBy}>
        {(agent) => (
          <Txt size="small" tone="4">
            {t("thread.delegatedBy", { agent: agentName(agent()) })}
          </Txt>
        )}
      </If>
      <If when={(value()?.text ?? "").length > 0}>
        <View testID={scopedTestId(scope, `bubble-${props.itemId}`)} class="max-w-[86%] rounded-(--radius-bubble) bg-bubble px-3 py-2">
          <MessageText parts={parts()} testID={scopedTestId(scope, `bubble-text-${props.itemId}`)} />
        </View>
      </If>
      <If when={(value()?.attachments.length ?? 0) > 0}>
        <View class="max-w-[86%] flex-row flex-wrap justify-end gap-1.5" testID={scopedTestId(scope, `attachments-${props.itemId}`)}>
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
      <If when={pending()}>
        <Txt testID={scopedTestId(scope, "pending-user-message")} size="small" tone="4">{t("delegation.queued")}</Txt>
      </If>
      <If when={rewindable()}>
        <View classList={{ "opacity-0 transition-opacity duration-150 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow() }}>
          <IconButton
            icon="rename"
            iconSize={14}
            size={24}
            label={rewindLabel()}
            disabled={busy()}
            tooltip={<Tip label={rewindLabel()} placement="bottom" />}
            onPress={rewind}
            testID={scopedTestId(scope, `rewind-${props.itemId}`)}
          />
        </View>
      </If>
    </View>
  );
}
