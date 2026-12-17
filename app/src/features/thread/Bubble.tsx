import { Mention } from "../../ui/Mention";
import { Popover } from "../../ui/Popover";
import { reviewContextLabel, terminalContextLabel, terminalRange, terminalTitle } from "../composer/contextLabel";
import { computed, createMotion, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { openThread } from "../../store/selection";
import { plainContextText } from "../../store/threads";
import type { ItemView, SelectionContextView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { MessageText, type MessagePart } from "../../ui/MessageText";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { ThreadCatalog } from "../composer/catalog";
import { messageSegments, type Invocations, type MessageSegment } from "../composer/richDraft";
import { MessageAttachments } from "../composer/Attachments";
import { ResultChip } from "../composer/ResultChip";
import { agentName } from "../../shared/names";
import { openFileInWorkbench } from "../../shared/panes";
import { fileHint, modelReference, threadHint } from "./references";
import { openLink } from "./open";
import { BrowserReference, remoteLinks } from "./WebLinks";
import { canRewind, isRewinding, rewindTo } from "./rewind";
import { DeliveryLine } from "./DeliveryLine";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { arrival } from "../../ui/motion";
import { watch } from "../../lib/reactive";

function SelectionChip(props: { segment: Extract<MessageSegment, { kind: "context" }>; record: SelectionContextView }) {
  const open = signal(false);
  const terminal = () => props.segment.contextKind === "terminal";
  const review = () => props.segment.contextKind === "review-comment";
  const label = () => selectionLabel(props.segment);
  const kind = () => {
    if (terminal()) return "terminal";
    if (props.segment.contextKind === "browser") return "html";
    return review() ? "diff" : "file";
  };
  const start = () => props.record.lineStart;
  const end = () => props.record.lineEnd;
  const lines = () => {
    const from = start();
    const to = end();
    return from != null && to != null ? terminalRange(from, to) : "";
  };
  return (
    <Popover
      open={open()}
      onOpenChange={(value) => open.set(value)}
      trigger={<Mention
        kind={kind()}
        label={label()}
        copyText={label()}
        place="message"
        testID="selection-context-chip"
      />}
    >
      <View class="w-[260px] gap-2 p-3" testID="selection-context-preview">
        <Txt tone="1" size="small">{terminal() ? terminalTitle(props.record.title) : props.record.title}</Txt>
        <If when={props.record.range || lines()}>
          {(range) => <Txt tone="3" size="small">{review() ? reviewContextLabel(range()) : range()}</Txt>}
        </If>
        <If when={props.record.browserTabId}>
          {(tab) => <BrowserReference tabId={tab()} onOpen={() => open.set(false)} />}
        </If>
        <If when={props.record.excerpt}>
          <Scroll smoothWheel class="max-h-[240px]">
            <View selectable><Txt tone="2" size="code">{props.record.excerpt}</Txt></View>
          </Scroll>
        </If>
      </View>
    </Popover>
  );
}

function selectionLabel(segment: Extract<MessageSegment, { kind: "context" }>) {
  if (segment.contextKind === "terminal") return terminalContextLabel(segment.label);
  if (segment.contextKind === "review-comment") return reviewContextLabel(segment.label);
  return segment.label;
}

function part(segment: MessageSegment, records: SelectionContextView[], envId: string): MessagePart {
  if (segment.kind === "context") {
    const record = records.find((entry) => entry.contextId === segment.contextId);
    if (record && segment.contextKind === "result") {
      return { kind: "custom", copyText: segment.label, render: () => (
        <ResultChip label={segment.label} contextId={segment.contextId} record={record} />
      ) };
    }
    if (record) return { kind: "custom", copyText: selectionLabel(segment), render: () => <SelectionChip segment={segment} record={record} /> };
  }
  if (segment.kind === "skill" || segment.kind === "command") {
    return { kind: "mention", mention: segment.kind, label: segment.text, copyText: segment.text };
  }
  if (segment.kind === "thread") {
    const threadId = segment.threadId;
    return {
      kind: "mention",
      mention: "thread",
      label: segment.title,
      copyText: plainContextText(segment.text),
      hint: threadHint({ envId, threadId }, segment.title),
      onPress: () => openThread(threadId, envId),
    };
  }
  if (segment.kind === "file") {
    const path = segment.path;
    return { kind: "mention", mention: "file", label: segment.label, copyText: segment.text, hint: fileHint(path), onPress: () => openFileInWorkbench(path) };
  }
  if (segment.kind === "model") {
    const model = modelReference(segment.agentId, segment.modelId, envId);
    if (model) return { kind: "mention", mention: "model", label: model.label, copyText: segment.text, agentKind: model.agentKind, hint: model.hint };
  }
  return { kind: "text", text: plainContextText(segment.text) };
}

function browserNote(records: SelectionContextView[] = []) {
  return records.length > 0 && records.every((record) => !!record.browserTabId);
}

export function messageParts(text: string, envId: string, records: SelectionContextView[] = [], tokens?: Invocations): MessagePart[] {
  const offsets = new Set(records.flatMap((record) => record.offsets));
  const content = browserNote(records) && text.endsWith("\n") ? text.slice(0, -1) : text;
  return messageSegments(content, offsets, 0, tokens).map((segment) => part(segment, records, envId));
}

export function Bubble(props: { itemId: string; rowKey: string; fresh: (key: string) => boolean }) {
  const scope = ThreadScopeContext();
  const enter = () => arrival(props.fresh(props.rowKey));
  const motion = createMotion({ enter: untracked(enter) });
  let shown = untracked(() => props.rowKey);
  watch(() => props.rowKey, (key) => {
    if (key === shown) return;
    shown = key;
    const spec = enter();
    if (spec) void motion.play(spec);
  });
  const value = () => scope.item(props.itemId);
  const catalog = ThreadCatalog();
  const parts = computed(() => messageParts(value()?.text ?? "", scope.envId() ?? "", value()?.selectionContext, catalog?.invocations()));
  const pending = () => value()?.status === "pending";
  const undelivered = () => {
    const item = value();
    return item?.delivery ? { ...item, delivery: item.delivery } : undefined;
  };
  const rewindable = () => !pending() && canRewind(scope.thread()) && (value()?.turnId ?? "") !== "";
  const busy = () => scope.thread()?.busy === true || isRewinding(scope.threadId() ?? "");
  const rewindLabel = () => (isRewinding(scope.threadId() ?? "") ? t("rewind.inProgress") : t("rewind.entry"));
  const rewind = () => {
    const thread = scope.thread();
    const current = value();
    if (thread && current) void rewindTo(thread, current.turnId, current.text);
  };
  return (
    <View class="group w-full items-end gap-1" style={motion.style}>
      <If when={value()?.delegatedBy}>
        {(agent) => (
          <Txt size="small" tone="4">
            {t("thread.delegatedBy", { agent: agentName(agent(), scope.thread()?.envId ?? "") })}
          </Txt>
        )}
      </If>
      <View class="w-full flex-row items-end justify-end gap-1">
        <If when={pending() && !undelivered()}>
          <View class="shrink-0 pb-2 pr-1">
            <Txt testID={scopedTestId(scope, "pending-user-message")} size="small" tone="4">{t("delegation.queued")}</Txt>
          </View>
        </If>
        <If when={rewindable()}>
          <View class="shrink-0 pb-1.5" classList={{ "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow() }}>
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
        <View class="max-w-[86%] shrink items-end gap-1">
          <If when={(value()?.attachments.length ?? 0) > 0}>
            <MessageAttachments
              envId={scope.thread()?.envId ?? ""}
              threadId={scope.threadId() ?? ""}
              attachments={value()?.attachments ?? []}
              selections={browserNote(value()?.selectionContext)}
              testID={scopedTestId(scope, `attachments-${props.itemId}`)}
            />
          </If>
          <If when={(value()?.text ?? "").length > 0}>
            <View testID={scopedTestId(scope, `bubble-${props.itemId}`)} class="max-w-full rounded-(--radius-bubble) bg-bubble px-3 py-2">
              <MessageText parts={parts()} hostLinks={remoteLinks(scope.selection())} onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread())} testID={scopedTestId(scope, `bubble-text-${props.itemId}`)} />
            </View>
          </If>
        </View>
      </View>
      <If when={undelivered()}>{(item) => <DeliveryLine item={item()} />}</If>
    </View>
  );
}

export function QueuedBubble(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const value = computed<ItemView | undefined>((previous) => scope.queued().find((item) => item.itemId === props.itemId) ?? previous);
  const catalog = ThreadCatalog();
  const parts = computed(() => messageParts(value()?.text ?? "", scope.envId() ?? "", value()?.selectionContext, catalog?.invocations()));
  return (
    <View testID={scopedTestId(scope, "queued-message")} class="w-full flex-row items-end justify-end gap-1">
      <View class="shrink-0 pb-2 pr-1"><Txt size="small" tone="4">{t("delegation.queued")}</Txt></View>
      <View class="max-w-[86%] shrink items-end gap-1 opacity-60">
        <If when={(value()?.attachments.length ?? 0) > 0}>
          <MessageAttachments
            envId={scope.envId() ?? ""}
            threadId={scope.threadId() ?? ""}
            attachments={value()?.attachments ?? []}
            selections={browserNote(value()?.selectionContext)}
            testID={scopedTestId(scope, `attachments-${props.itemId}`)}
          />
        </If>
        <If when={(value()?.text ?? "").length > 0}>
          <View class="max-w-full rounded-(--radius-bubble) bg-bubble px-3 py-2">
            <MessageText parts={parts()} hostLinks={remoteLinks(scope.selection())} onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread())} />
          </View>
        </If>
      </View>
    </View>
  );
}
