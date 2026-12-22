import { Mention } from "../../ui/Mention";
import { Popover } from "../../ui/Popover";
import { reviewContextLabel, terminalContextLabel, terminalRange, terminalTitle } from "../composer/contextLabel";
import { computed, createMotion, Scroll, signal, untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { openThread } from "../../store/selection";
import { DraftImageThread } from "../../store/images";
import { modelName } from "../../store/models";
import { canRestoreQueued, composerDrafts, plainContextText, updateQueued } from "../../store/threads";
import { agentOf, isOnline } from "../../store/session";
import { failureText } from "../../shared/failures";
import { report, reportAsync } from "../../shared/feedback";
import { offerUndo } from "../../shared/notices";
import { pressedSlot } from "../../ui/failure";
import { TextField } from "../../ui/TextField";
import { RichEditor } from "../../ui/RichEditor";
import { createComposerEditor } from "../composer/editor";
import { sideQuestion } from "../composer/mentions";
import { isClearCommand } from "../composer/fresh";
import type { AttachmentView, ItemView, PreviewKind, QueueAction, SelectionContextView } from "../../store/types";
import { attachmentKind } from "../../store/assets";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { MessageText, messageCopyText, type MessagePart } from "../../ui/MessageText";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { ThreadCatalog } from "../composer/catalog";
import { messageSegments, type Invocations, type MessageSegment } from "../composer/richDraft";
import { MessageAttachments } from "../composer/Attachments";
import { AttachmentChip } from "./AttachmentChip";
import type { AttachmentSubject } from "./openFile";
import { ResultChip } from "../composer/ResultChip";
import { agentName } from "../../shared/names";
import { openFileInWorkbench } from "../../shared/panes";
import { fileHint, modelReference, threadHint } from "./references";
import { openLink } from "./open";
import { BrowserReference, remoteLinks } from "./WebLinks";
import { canRewind, isRewinding, rewindTo } from "./rewind";
import { EditComposer } from "../composer/EditComposer";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { CopyIconButton } from "../../shared/CopyButton";
import { formatStamp } from "../../i18n/format";
import { prefs } from "../settings/prefs";
import { draftsChanged } from "../../shared/drafts";
import { rowText } from "./reading";
import { DeliveryLine } from "./DeliveryLine";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { arrival, glide, Pop } from "../../ui/motion";
import { task, watch } from "../../lib/reactive";
import { scrollbarTheme } from "../../ui/scrollbar";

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
      size="medium"
      onOpenChange={(value) => open.set(value)}
      trigger={<Mention
        kind={kind()}
        label={label()}
        copyText={label()}
        place="message"
        testID="selection-context-chip"
      />}
    >
      <View class="gap-2 p-3" testID="selection-context-preview">
        <Txt tone="1" size="small">{terminal() ? terminalTitle(props.record.title) : props.record.title}</Txt>
        <If when={props.record.range || lines()}>
          {(range) => <Txt tone="3" size="small">{review() ? reviewContextLabel(range()) : range()}</Txt>}
        </If>
        <If when={props.record.browserTabId}>
          {(tab) => <BrowserReference tabId={tab()} onOpen={() => open.set(false)} />}
        </If>
        <If when={props.record.excerpt}>
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-[240px]">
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

function part(segment: MessageSegment, records: SelectionContextView[], envId: string, gallery: AttachmentSubject[]): MessagePart {
  if (segment.kind === "attachment") {
    const id = records.find(record => record.contextId === segment.contextId)?.attachmentId;
    const subject = gallery.find(({ attachment }) => segment.contextId ? attachment.id === id : attachment.name === segment.label);
    if (!subject) return { kind: "text", text: segment.label };
    return {
      kind: "attachment", attachmentId: subject.attachment.id, token: segment.text, copyText: subject.attachment.name,
      render: () => <AttachmentChip subject={subject} gallery={gallery} />,
    };
  }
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

export function messageParts(text: string, envId: string, records: SelectionContextView[] = [], tokens?: Invocations,
  attachments: AttachmentView[] = [], threadId: string | null = null): MessagePart[] {
  const offsets = new Set(records.flatMap((record) => record.offsets));
  const content = browserNote(records) && text.endsWith("\n") ? text.slice(0, -1) : text;
  const gallery: AttachmentSubject[] = attachments.map(attachment => ({ kind: "attachment", attachment, envId, threadId }));
  const names = new Set(attachments.map(file => file.name));
  return messageSegments(content, offsets, 0, tokens, names).map((segment) => part(segment, records, envId, gallery));
}

const staysInRow: Record<PreviewKind, boolean> = {
  image: true, video: true, audio: false, pdf: false, html: false, mermaid: false, model: false, text: false, file: false,
};

export function rowAttachments(parts: MessagePart[], attachments: AttachmentView[] = []) {
  const inline = new Set(parts.flatMap(part => part.kind === "attachment" ? [part.attachmentId] : []));
  return attachments.filter(file => staysInRow[attachmentKind(file)] || !inline.has(file.id));
}

const editingMessage = signal<string | null>(null);

export function Bubble(props: { itemId: string; rowKey: string; fresh: (key: string) => boolean; bound: () => boolean }) {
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
  const text = rowText(props.bound, () => value()?.text);
  const catalog = ThreadCatalog();
  const parts = computed(() => messageParts(text(), scope.envId() ?? "", value()?.selectionContext, catalog?.invocations(), value()?.attachments, scope.threadId()));
  const media = computed(() => rowAttachments(parts(), value()?.attachments));
  const pending = () => value()?.status === "pending";
  const undelivered = () => {
    const item = value();
    return item?.delivery ? { ...item, delivery: item.delivery } : undefined;
  };
  const rewindable = () => !pending() && canRewind(scope.thread()) && (value()?.turnId ?? "") !== "";
  const rewind = () => {
    const thread = scope.thread();
    const current = value();
    if (thread && current) void rewindTo(thread, current.turnId, messageCopyText(parts()));
  };
  const editKey = () => `${scope.role}:${scope.envId() ?? ""}:${scope.threadId() ?? ""}:${props.itemId}`;
  const editing = () => editingMessage() === editKey();
  const draftKey = () => composerDrafts.key(scope.envId() ?? "", `edit-${scope.threadId() ?? ""}-${props.itemId}`);
  const copyText = () => messageCopyText(parts());
  const editable = () => !pending() && !!scope.thread() && !scope.thread()?.archived && text().trim().length > 0;
  const latest = () => {
    const { ids, item } = scope.rowItems();
    return ids.findLast((id) => item(id)?.kind === "userMsg") === props.itemId;
  };
  const startEdit = () => {
    const target = scope.selection();
    if (!target || !composerDrafts.editMessage(draftKey(), target, props.itemId)) return report({ ok: false, code: "notFound" });
    draftsChanged();
    editingMessage.set(editKey());
  };
  const morph = glide(editing, undefined, 200);
  const bubble = () => (
    <View class="max-w-[86%] shrink items-end gap-1">
      <If when={media().length > 0}>
        <MessageAttachments
          envId={scope.thread()?.envId ?? ""}
          threadId={scope.threadId() ?? ""}
          attachments={media()}
          selections={browserNote(value()?.selectionContext)}
          testID={scopedTestId(scope, `attachments-${props.itemId}`)}
        />
      </If>
      <If when={text().length > 0}>
        <View testID={scopedTestId(scope, `bubble-${props.itemId}`)} class="max-w-full rounded-(--radius-bubble) bg-bubble px-3 py-2">
          <MessageText parts={parts()} hostLinks={remoteLinks(scope.selection())} onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread())} testID={scopedTestId(scope, `bubble-text-${props.itemId}`)} />
        </View>
      </If>
    </View>
  );
  return (
    <View ref={morph} class="group w-full items-end gap-1" style={motion.style}>
      <If when={value()?.delegatedBy}>
        {(agent) => (
          <Txt size="small" tone="4">
            {t("thread.delegatedBy", { agent: agentName(agent(), scope.thread()?.envId ?? "") })}
          </Txt>
        )}
      </If>
      <If when={editing()} else={
        <>
          <View class="w-full flex-row items-end justify-end gap-1">
            <If when={pending() && !undelivered()}>
              <View class="shrink-0 pb-2 pr-1">
                <Txt testID={scopedTestId(scope, "pending-user-message")} size="small" tone="4">{t("delegation.queued")}</Txt>
              </View>
            </If>
            <ContextMenu trigger={bubble()} open={rewindable() ? undefined : false}>
              <MenuItem label={t("rewind.menu")} disabled={!rewindable() || scope.thread()?.busy === true || isRewinding(scope.threadId() ?? "")}
                testID={scopedTestId(scope, `rewind-${props.itemId}`)} onSelect={rewind} />
            </ContextMenu>
          </View>
          <If when={!pending()}>
            <View testID={scopedTestId(scope, `bubble-actions-${props.itemId}`)} class="-mr-[5px] flex-row items-center gap-0.5 focus-within:opacity-100"
              classList={{ "opacity-0 group-hover:opacity-100": !isNarrow() && !latest() }}>
              <View class="pr-1"><Txt size="small" tone="4" tabular>{formatStamp(value()?.createdAt ?? 0, prefs().timeFormat)}</Txt></View>
              <CopyIconButton iconSize={14} size={24} label={t("thread.copy")} tip={{ placement: "bottom" }} text={copyText}
                testID={scopedTestId(scope, `bubble-copy-${props.itemId}`)} />
              <If when={editable()}>
                <IconButton icon="rename" iconSize={14} size={24} label={t("edit.message")}
                  tooltip={<Tip label={t("edit.message")} placement="bottom" />}
                  onPress={startEdit} testID={scopedTestId(scope, `bubble-edit-${props.itemId}`)} />
              </If>
            </View>
          </If>
        </>
      }>
        <Pop class="w-full">
          <DraftImageThread.Provider value={scope.threadId}>
            <EditComposer draftKey={draftKey()} onClose={() => editingMessage.update((current) => (current === editKey() ? null : current))} />
          </DraftImageThread.Provider>
        </Pop>
      </If>
      <If when={undelivered()}>{(item) => <DeliveryLine item={item()} />}</If>
    </View>
  );
}

function QueuedInput(props: {
  item: ItemView;
  parts: MessagePart[];
  value: string;
  disabled: boolean;
  onEdit: (text: string) => void;
  onCommit: () => void;
}) {
  const scope = ThreadScopeContext();
  const testID = scopedTestId(scope, "queue-input");
  const inline = new Map(props.parts.flatMap(part => part.kind === "attachment" ? [[part.token, part.render] as const] : []));
  if (!inline.size) {
    return <TextField value={props.value} label={t("queue.edit")} placeholder="" width="full" testID={testID}
      autoFocus disabled={props.disabled} onEdit={props.onEdit} submitOnly onCommit={props.onCommit} />;
  }
  const editor = createComposerEditor({
    envId: () => scope.envId() ?? "",
    modelLabel: (id, model) => modelName(agentOf(id, scope.envId() ?? ""), model),
    contextOffsets: () => new Set(props.item.selectionContext.flatMap(record => record.offsets)),
    media: computed(() => []),
    renderReference: token => inline.get(token)?.(),
    onChange: props.onEdit,
    onSend: props.onCommit,
  });
  editor.load(props.item.text, ThreadCatalog()?.invocations() ?? new Map());
  editor.setSendKey("enter", false);
  return <RichEditor editor={editor.session} autoFocus testID={testID} placeholder={t("queue.edit")} />;
}

export function QueuedBubble(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const value = computed<ItemView | undefined>((previous: ItemView | undefined) => scope.queued().find((item) => item.itemId === props.itemId) ?? previous);
  const catalog = ThreadCatalog();
  const parts = computed(() => messageParts(value()?.text ?? "", scope.envId() ?? "", value()?.selectionContext, catalog?.invocations(), value()?.attachments, scope.threadId()));
  const media = computed(() => rowAttachments(parts(), value()?.attachments));
  const edit = signal<string>();
  const thread = scope.thread;
  const online = () => isOnline(scope.envId() ?? "");
  const busy = () => thread()?.busy === true;
  const canSteer = () => {
    const current = thread();
    return current?.status === "running" && agentOf(current.agentId, current.envId)?.capabilities.steer
      && value()?.text.trim().toLowerCase() !== "/compact";
  };
  const act = task(async (action: QueueAction) => {
    const target = scope.selection();
    const itemId = props.itemId;
    if (!target || !online()) return;
    const slot = pressedSlot();
    const result = await updateQueued(target, itemId, action, action === "edit" ? edit() : undefined).catch(() => ({ ok: false }));
    if (!result.ok) return report(result, failureText, slot);
    if (props.itemId === itemId) edit.set(undefined);
    if (action === "remove" && canRestoreQueued(target.envId)) offerUndo({
      key: "queue",
      icon: "trash",
      text: (count) => count > 1 ? t("notice.queue.many", { count }) : t("notice.queue.one"),
      undo: () => void reportAsync(updateQueued(target, itemId, "restore")),
    });
  });
  const invalid = () => {
    const text = edit()?.trim() ?? "";
    return !text || sideQuestion(text) !== null || isClearCommand(text) || text.toLowerCase() === "/compact";
  };
  watch(() => props.itemId, () => edit.set(undefined));
  const disabled = () => !online() || act.busy();
  return (
    <View testID={scopedTestId(scope, "queued-message")} class="group w-full flex-row items-end justify-end gap-1">
      <If when={edit() !== undefined} else={
        <View class="shrink-0 flex-row items-center pb-1.5" classList={{ "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100": !isNarrow() && busy() }}>
          <If when={!busy() || canSteer()}>
            <IconButton testID={scopedTestId(scope, "queue-send")} icon={busy() ? "steer" : "arrow-up"} size={24}
              label={busy() ? t("composer.steerMessage") : t("composer.send")} disabled={disabled()} onPress={() => void act(busy() ? "steer" : "send")} />
          </If>
          <If when={value()?.text && value()?.text.trim().toLowerCase() !== "/compact"}>
            <IconButton testID={scopedTestId(scope, "queue-edit")} icon="rename" size={24}
              label={t("queue.edit")} disabled={disabled()} onPress={() => edit.set(value()?.text)} />
          </If>
          <IconButton testID={scopedTestId(scope, "queue-remove")} icon="trash" size={24}
            label={t("queue.remove")} disabled={disabled()} onPress={() => void act("remove")} />
        </View>
      }>
        <If when={value()}>{(item) => <QueuedInput item={item()} parts={parts()} value={edit() ?? ""} disabled={disabled()} onEdit={edit.set}
          onCommit={() => { if (!disabled() && !invalid()) void act("edit"); }} />}</If>
        <IconButton label={t("common.done")} icon="check" size={24} testID={scopedTestId(scope, "queue-save")}
          disabled={disabled() || invalid()} onPress={() => void act("edit")} />
        <IconButton label={t("common.cancel")} icon="close" size={24} disabled={act.busy()} onPress={() => edit.set(undefined)} />
      </If>
      <If when={edit() === undefined}>
        <View class="shrink-0 pb-2 pr-1"><Txt size="small" tone="4">{busy() ? t("delegation.queued") : t("queue.pending")}</Txt></View>
        <View class="min-w-0 max-w-[86%] shrink items-end gap-1 opacity-60">
          <If when={media().length > 0}>
            <MessageAttachments
              envId={scope.envId() ?? ""}
              threadId={scope.threadId() ?? ""}
              attachments={media()}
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
      </If>
    </View>
  );
}
