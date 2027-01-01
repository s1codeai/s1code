import { computed, untracked, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { CopyIconButton } from "../../../shared/CopyButton";
import { draftsChanged, requestDraftFocus } from "../../../shared/drafts";
import { failureText } from "../../../shared/failures";
import { copyText, report } from "../../../shared/feedback";
import { recallQueued, updateQueued } from "../../../store/threads";
import type { QueueAction, SelectionContextView } from "../../../store/types";
import { pressedSlot } from "../../../ui/failure";
import { IconButton } from "../../../ui/IconButton";
import { MentionTags } from "../../../ui/Mention";
import { ContextMenu, MenuHeader, MenuItem } from "../../../ui/Menu";
import { messageCopyText, type MessagePart } from "../../../ui/MessageText";
import { SelectionArea } from "../../../ui/Result";
import { focusRing, messageRoom, projectBubble } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { createResultReference } from "../../composer/ResultChip";
import { BubbleActions, createOwnMessage, createQueued, OwnAttachments, OwnWords, type OwnMessageProps } from "../../thread/Bubble";
import { DeliveryLine } from "../../thread/DeliveryLine";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { projectOfThread } from "../openItem";
import { TaskMenuItem } from "../TaskMenuItem";
import { Beside, besideRoom, touch } from "./Beside";
import { replyTo } from "./Said";
import { dateAndTime } from "./TimeMark";

function Quote(props: { record: SelectionContextView }) {
  const { locate, items } = createResultReference({ label: untracked(() => props.record.title), contextId: untracked(() => props.record.contextId), record: untracked(() => props.record) });
  return (
    <ContextMenu class="w-full" trigger={
      <View role="button" focusable accessibilityLabel={props.record.title} testID="sent-quote" onPress={locate}
        class={`group mb-1.5 w-full border-l-2 border-line-2 pl-2 ${focusRing}`}>
        <Txt size="ui" tone="3" hoverTone="1" lines={1}>{props.record.title}</Txt>
      </View>
    }>
      {items()}
    </ContextMenu>
  );
}

function splitQuotes(parts: MessagePart[], records: SelectionContextView[] = [], threadId: string | null) {
  const quotes = records.filter((record) => record.resultFormat === "text" && record.sourceItemId && (!record.sourceThreadId || record.sourceThreadId === threadId));
  if (!quotes.length) return { quotes, words: parts };
  const lifted = new Set(quotes.map((record) => record.contextId));
  const words = parts.filter((part) => part.kind !== "custom" || !part.contextId || !lifted.has(part.contextId));
  const [first, ...rest] = words;
  return { quotes, words: first?.kind === "text" ? [{ ...first, text: first.text.trimStart() }, ...rest] : words };
}

function Words(props: { parts: MessagePart[]; records?: SelectionContextView[]; threadId: string | null; testID: string; textID?: string; children?: JSX.Element }) {
  const split = computed(() => splitQuotes(props.parts, props.records, props.threadId));
  return (
    <View testID={props.testID} class={projectBubble.user}>
      <Each of={split().quotes} key={(record) => record.contextId}>{(record) => <Quote record={record()} />}</Each>
      <MentionTags.Provider value><OwnWords parts={split().words} testID={props.textID} /></MentionTags.Provider>
      {props.children}
    </View>
  );
}

function Right(props: { children: JSX.Element }) {
  return <View class={`${messageRoom} items-end`}>{props.children}</View>;
}

export function Asked(props: OwnMessageProps) {
  const scope = ThreadScopeContext();
  const { value, text, parts, media, undelivered, pending, style } = createOwnMessage(props);
  const words = () => messageCopyText(parts());
  const id = (name: string) => scopedTestId(scope, `${name}-${props.itemId}`);
  const reply = replyTo(() => props.itemId, words);
  const beside = () => (
    <If when={!pending()}>
      <Beside side="start" itemId={props.itemId} testID={id("bubble-actions")}>
        <CopyIconButton label={t("thread.copy")} tip={{ placement: "top" }} text={words} testID={id("bubble-copy")} />
        <If when={reply()}>{(run) => <IconButton icon="reply" label={t("workstream.lead.reply")} tip={{ placement: "top" }} testID={id("bubble-reply")} onPress={() => run()()} />}</If>
      </Beside>
    </If>
  );
  const box = () => (
    <View class="min-w-0 items-end gap-1.5" focusable={false} onPress={touch(props.itemId)}>
      <OwnAttachments itemId={props.itemId} value={value()} media={media()} />
      <If when={text().length > 0} else={beside()}>
        <Words parts={parts()} records={value()?.selectionContext} threadId={scope.threadId()} testID={id("bubble")} textID={id("bubble-text")}>{beside()}</Words>
      </If>
    </View>
  );
  return (
    <View class="w-full items-end" style={style}>
      <View class="group w-full flex-row justify-end" style={{ paddingLeft: besideRoom }}>
        <Right>
          <SelectionArea class="items-end">
            {(selected) => (
              <ContextMenu area trigger={box()}>
                <MenuHeader label={dateAndTime(value()?.createdAt ?? 0)} />
                <If when={reply(selected)}>{(run) => <MenuItem icon="reply" label={t("workstream.lead.reply")} testID={id("message-reply")} onSelect={() => run()()} />}</If>
                <MenuItem icon="copy" label={t("thread.copy")} testID={id("message-copy")} onSelect={() => copyText(selected() || words(), "message")} />
                <TaskMenuItem project={projectOfThread(scope.threadId(), scope.envId() ?? "")} text={() => selected() || words()} testID={id("message-task")} />
              </ContextMenu>
            )}
          </SelectionArea>
        </Right>
      </View>
      <If when={undelivered()}>{(item) => <DeliveryLine item={item()} />}</If>
    </View>
  );
}

export function Waiting(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const { value, parts, media, state, leave, disabled } = createQueued(props);
  const text = () => value()?.text ?? "";
  const run = async (act: (target: NonNullable<ReturnType<typeof scope.selection>>) => Promise<{ ok: boolean }>) => {
    const target = scope.selection();
    if (!target || disabled()) return;
    const slot = pressedSlot();
    const result = await act(target);
    if (!result.ok) return report(result, failureText, slot);
  };
  const recall = () => run(async (target) => {
    const result = await recallQueued(target, props.itemId);
    if (result.ok) {
      draftsChanged();
      requestDraftFocus(target);
    }
    return result;
  });
  const send = (action: QueueAction) => void run((target) => updateQueued(target, props.itemId, action));
  const actions = computed(() => [
    ...leave(send),
    { id: "recall", icon: "rename" as const, label: t("queue.recall"), title: t("queue.recall"), run: () => void recall() },
  ]);
  const box = () => (
    <View class="min-w-0 items-end gap-1.5 opacity-60">
      <OwnAttachments itemId={props.itemId} value={value()} media={media()} />
      <If when={text()}>
        <Words parts={parts()} records={value()?.selectionContext} threadId={scope.threadId()} testID={scopedTestId(scope, `queued-${props.itemId}`)} />
      </If>
    </View>
  );
  return (
    <View testID={scopedTestId(scope, "queued-message")} class="w-full items-end">
      <Right>
        <SelectionArea class="items-end">
          {(selected) => (
            <ContextMenu area trigger={box()}>
              <If when={untracked(text)}>
                <MenuItem icon="copy" label={t("thread.copy")} testID={scopedTestId(scope, "queue-menu-copy")} onSelect={() => copyText(selected() || text(), "text")} />
              </If>
              <Each of={untracked(actions)} key={(action) => action.id}>
                {(action) => <MenuItem icon={action().icon} label={action().label} testID={scopedTestId(scope, `queue-menu-${action().id}`)} disabled={disabled()} onSelect={action().run} />}
              </Each>
            </ContextMenu>
          )}
        </SelectionArea>
      </Right>
      <BubbleActions testID={scopedTestId(scope, `queue-actions-${props.itemId}`)}>
        <Txt size="small" tone="4" lines={1} testID={scopedTestId(scope, "queue-state")}>{state()}</Txt>
        <Each of={actions()} key={(action) => action.id}>
          {(action) => <IconButton testID={scopedTestId(scope, `queue-${action().id}`)} icon={action().icon} tip={{ placement: "bottom" }}
            label={action().title} disabled={disabled()} onPress={action().run} />}
        </Each>
      </BubbleActions>
    </View>
  );
}
