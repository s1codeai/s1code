import { ControlRow } from "../../ui/ControlRow";
import { Mention } from "../../ui/Mention";
import { Popover } from "../../ui/Popover";
import { bubbleFrame } from "../../ui/styles";
import { reviewContextLabel, terminalContextLabel, terminalRange, terminalTitle } from "../composer/contextLabel";
import { computed, createMotion, Scroll, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { previewLinkedThread } from "../environments/linkedView";
import { contextThread } from "./links";
import { openThread } from "../../store/selection";
import { DraftImageThread } from "../../store/images";
import { canRestoreQueued, composerDrafts, plainContextText, updateQueued } from "../../store/threads";
import { agentOf, isOnline } from "../../store/session";
import { modelName } from "../../store/models";
import { failureText } from "../../shared/failures";
import { copyText, report, reportAsync } from "../../shared/feedback";
import { offerUndo } from "../../shared/notices";
import { pressedSlot } from "../../ui/failure";
import { sideQuestion } from "../composer/mentions";
import { isClearCommand } from "../composer/fresh";
import type { AttachmentView, ItemView, PreviewKind, QueueAction, SelectionContextView } from "../../store/types";
import { attachmentKind } from "../../store/assets";
import { Button } from "../../ui/Button";
import { Clamp } from "../../ui/Clamp";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { isNarrow } from "../../ui/layout";
import { MessageText, messageCopyText, type MessagePart } from "../../ui/MessageText";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { ThreadCatalog } from "../composer/catalog";
import { messageSegments, type Invocations, type MessageSegment } from "../composer/richDraft";
import { MessageAttachments } from "../composer/Attachments";
import { AttachmentChip } from "./AttachmentChip";
import type { DraftReferences } from "../composer/ComposerBar";
import type { AttachmentSubject } from "./openFile";
import { itemMentions } from "../composer/MentionPanel";
import { ResultChip } from "../composer/ResultChip";
import { agentName } from "../../shared/names";
import { openFileInWorkbench } from "../../shared/panes";
import { fileHint, modelReference, threadHint } from "./references";
import { openLink } from "./open";
import { messageReferences } from "./AgentText";
import { BrowserReference, webLinks } from "./WebLinks";
import { canRewind, isRewinding, rewindTo } from "./rewind";
import { EditComposer, QueuedComposer } from "../composer/EditComposer";
import { ContextMenu, Menu, MenuHeader, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { ResultContext, SelectionArea } from "../../ui/Result";
import { FileMenu } from "../workbench/FileItems";
import { isCompactCommand } from "../workbench/compact";
import { CopyIconButton } from "../../shared/CopyButton";
import { formatStamp } from "../../i18n/format";
import { prefs } from "../settings/prefs";
import { sidebarNow } from "../sidebar/view";
import { draftsChanged } from "../../shared/drafts";
import { selectionTitle } from "./quote";
import { rowText } from "./reading";
import { DeliveryLine } from "./DeliveryLine";
import { ChatHostContext, type ChatHost } from "./host";
import { MessageSlot } from "./MessageStatus";
import { WorktreeSetup } from "./WorktreeSetup";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { arrival, landed, Morph, moving } from "../../ui/motion";
import { onGlance } from "./glance";
import { watch } from "../../lib/reactive";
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
          <Scroll scrollbar={scrollbarTheme} smoothWheel class="max-h-60">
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

function part(segment: MessageSegment, records: SelectionContextView[], envId: string, gallery: AttachmentSubject[], threadId: string | null, host?: ChatHost): MessagePart {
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
    if (record?.projectItem) {
      return { kind: "mention", mention: itemMentions[record.projectItem], label: segment.label, copyText: segment.label, hint: { label: record.excerpt.slice(0, 240) || segment.label }, onPress: () => {
        if (threadId) host?.openItem({ envId, threadId }, record);
      } };
    }
    if (record) return { kind: "custom", copyText: selectionLabel(segment), render: () => <SelectionChip segment={segment} record={record} /> };
  }
  if (segment.kind === "skill" || segment.kind === "command") {
    return { kind: "mention", mention: segment.kind, label: segment.text, copyText: segment.text };
  }
  if (segment.kind === "machine") {
    return { kind: "mention", mention: "machine", label: segment.label, copyText: segment.label };
  }
  if (segment.kind === "thread") {
    const target = contextThread(segment.threadId, envId);
    return {
      kind: "mention",
      mention: "thread",
      label: segment.title,
      copyText: plainContextText(segment.text),
      hint: threadHint(target, segment.title),
      onPress: () => {
        if (!previewLinkedThread(envId, target.envId, target.threadId)) openThread(target.threadId, target.envId);
      },
    };
  }
  if (segment.kind === "file") {
    const path = segment.path;
    const open = () => openFileInWorkbench(path);
    return {
      kind: "mention", mention: "file", label: segment.label, copyText: segment.text, hint: fileHint(path), onPress: open,
      menu: (trigger) => <FileMenu subject={{ kind: "workspace", envId, threadId, path }} trigger={trigger} open={open} />,
    };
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
  attachments: AttachmentView[] = [], threadId: string | null = null, host?: ChatHost): MessagePart[] {
  const offsets = new Set(records.flatMap((record) => record.offsets));
  const content = browserNote(records) && text.endsWith("\n") ? text.slice(0, -1) : text;
  const gallery: AttachmentSubject[] = attachments.map(attachment => ({ kind: "attachment", attachment, envId, threadId }));
  const names = new Set(attachments.map(file => file.name));
  return messageSegments(content, offsets, 0, tokens, names).map((segment) => part(segment, records, envId, gallery, threadId, host));
}

const staysInRow: Record<PreviewKind, boolean> = {
  image: true, video: true, audio: false, pdf: false, html: false, mermaid: false, model: false, text: false, file: false,
};

export function rowAttachments(parts: MessagePart[], attachments: AttachmentView[] = []) {
  const inline = new Set(parts.flatMap(part => part.kind === "attachment" ? [part.attachmentId] : []));
  return attachments.filter(file => staysInRow[attachmentKind(file)] || !inline.has(file.id));
}

const afloat = "absolute right-0 top-full -mt-0.5 h-6";

function BubbleActions(props: { testID?: string; hidden?: boolean; floating?: boolean; children: JSX.Element }) {
  return (
    <View testID={props.testID} class="flex-row items-center justify-end focus-within:opacity-100"
      classList={{ "mt-1 min-h-6": !props.floating, [afloat]: props.floating === true, "opacity-60": props.floating === true && isNarrow(), "opacity-0 group-hover:opacity-100": props.hidden === true && !isNarrow() }}>
      <ControlRow height={24} place={props.floating ? "end" : "messageEnd"}>{props.children}</ControlRow>
    </View>
  );
}

const bubbleTint = "bg-bubble dark:bg-surface-1";

const editingMessage = signal<string | null>(null);

function Brief(props: { identity: string; children: JSX.Element }) {
  return <Clamp limit={64} slack={24} identity={props.identity} testID="brief-more">{props.children}</Clamp>;
}

function OwnMessageItems(props: { id: (name: string) => string; copy: () => void; edit?: () => void; aside?: () => void; rewind?: () => void }) {
  const { edit, aside, rewind } = untracked(() => ({ edit: props.edit, aside: props.aside, rewind: props.rewind }));
  return (
    <>
      <MenuItem icon="copy" label={t("thread.copy")} testID={props.id("message-copy")} onSelect={props.copy} />
      <If when={edit}>
        {(run) => <MenuItem icon="rename" label={t("edit.message")} testID={props.id("message-edit")} onSelect={() => run()()} />}
      </If>
      <If when={aside}>
        {(run) => <MenuItem icon="chat" label={t("context.addToSideChat")} testID={props.id("message-aside")} onSelect={() => run()()} />}
      </If>
      <If when={rewind}>
        {(run) => <MenuItem icon="history" destructive asks label={t("rewind.menu")} testID={props.id("rewind")} onSelect={() => run()()} />}
      </If>
    </>
  );
}

export function Bubble(props: { itemId: string; rowKey: string; setup: boolean; floating?: (at: number) => string; fresh: (key: string) => boolean; bound: () => boolean }) {
  const scope = ThreadScopeContext();
  const host = ChatHostContext();
  const enter = () => arrival(props.fresh(props.rowKey));
  const motion = createMotion({ enter: untracked(enter) });
  let shown = untracked(() => props.rowKey);
  watch(() => props.rowKey, (key) => {
    if (key === shown) return;
    shown = key;
    const spec = enter();
    if (spec) void motion.play(spec);
  });
  onGlance(() => props.itemId, () => { if (untracked(moving)) void motion.play(landed); });
  const value = () => scope.item(props.itemId);
  const text = rowText(props.bound, () => value()?.text);
  const catalog = ThreadCatalog();
  const parts = computed(() => messageParts(text(), scope.envId() ?? "", value()?.selectionContext, catalog?.invocations(), value()?.attachments, scope.threadId(), host));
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
  const words = () => messageCopyText(parts());
  const editable = () => !pending() && !!scope.thread() && !scope.thread()?.archived && text().trim().length > 0;
  const startEdit = () => {
    const target = scope.selection();
    if (!target || !composerDrafts.editMessage(draftKey(), target, props.itemId)) return report({ ok: false, code: "notFound" });
    draftsChanged();
    editingMessage.set(editKey());
  };
  const brief = () => host.briefedBy(scope.thread());
  const results = ResultContext();
  const rewinding = () => scope.thread()?.busy === true || isRewinding(scope.threadId() ?? "");
  const aside = (selected: () => string) => {
    const take = results?.aside;
    return take && (() => {
      const text = selected() || words();
      take({ itemId: props.itemId, title: selectionTitle(text), value: text, format: "text" });
    });
  };
  const actions = (selected: () => string) => ({
    id: (name: string) => scopedTestId(scope, `${name}-${props.itemId}`),
    copy: () => copyText(selected() || words(), "message"),
    edit: editable() ? startEdit : undefined,
    aside: aside(selected),
    rewind: rewindable() && !rewinding() ? rewind : undefined,
  });
  const message = () => (
    <MessageText parts={parts()} references={messageReferences(scope)} hostLinks={webLinks(scope.selection())} onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread())} testID={scopedTestId(scope, `bubble-text-${props.itemId}`)} />
  );
  const bubble = (surface: (view: ViewRef) => void) => (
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
        <View ref={surface} testID={scopedTestId(scope, `bubble-${props.itemId}`)} class={bubbleFrame}>
          <If when={value()?.delegatedBy && brief()} else={message()}><Brief identity={props.itemId}>{message()}</Brief></If>
        </View>
      </If>
    </View>
  );
  const time = () => {
    const at = value()?.createdAt ?? 0;
    return props.floating ? props.floating(at) : formatStamp(at, prefs().timeFormat, sidebarNow());
  };
  const slot = () => (
    <>
      <If when={props.setup}><WorktreeSetup /></If>
      <If when={undelivered()}>{(item) => <DeliveryLine item={item()} />}</If>
    </>
  );
  return (
    <View class="group w-full items-end gap-1" classList={{ "-mb-6 pb-6": props.floating !== undefined }} style={motion.style}>
      <If when={value()?.delegatedBy}>
        {(agent) => (
          <Txt size="small" tone="4">
            {brief() ?? t("thread.delegatedBy", { agent: agentName(agent(), scope.thread()?.envId ?? "") })}
          </Txt>
        )}
      </If>
      <Morph class="w-full" tint={bubbleTint} open={editing()} identity={editKey()} rest={(surface) => (
        <View class="relative w-full items-end" classList={{ "pb-4": isNarrow() && !pending() && !props.floating }}>
          <SelectionArea class="items-end">
            {(selected) => <ContextMenu area trigger={bubble(surface)}><OwnMessageItems {...actions(selected)} /></ContextMenu>}
          </SelectionArea>
          <If when={!pending() && !props.setup} else={
            <If when={props.floating && !props.setup} else={<MessageSlot>{slot()}</MessageSlot>}>
              <View class="absolute inset-x-0 top-full items-end">{slot()}</View>
            </If>
          }>
            <BubbleActions hidden floating={props.floating !== undefined} testID={scopedTestId(scope, `bubble-actions-${props.itemId}`)}>
              <If when={props.floating && isNarrow()} else={
                <>
                  <Txt size="small" tone="4" tabular>{time()}</Txt>
                  <CopyIconButton label={t("thread.copy")} tip={{ placement: "bottom" }} text={words}
                    testID={scopedTestId(scope, `bubble-copy-${props.itemId}`)} />
                  <If when={editable()}>
                    <IconButton icon="rename" label={t("edit.message")}
                      tooltip={<Tip label={t("edit.message")} placement="bottom" />}
                      onPress={startEdit} testID={scopedTestId(scope, `bubble-edit-${props.itemId}`)} />
                  </If>
                </>
              }>
                <Menu label={t("thread.more")} align="end" trigger={<MenuIconTrigger icon="more" testID={scopedTestId(scope, `bubble-more-${props.itemId}`)} />}>
                  <MenuHeader label={time()} />
                  <OwnMessageItems {...actions(() => "")} />
                </Menu>
              </If>
            </BubbleActions>
          </If>
        </View>
      )}>
        {() => (
          <DraftImageThread.Provider value={scope.threadId}>
            <EditComposer open={editing()} draftKey={draftKey()} onClose={() => editingMessage.update((current) => (current === editKey() ? null : current))} />
          </DraftImageThread.Provider>
        )}
      </Morph>
    </View>
  );
}

type QueuedAction = { id: string; icon: IconName; label: string; title: string; run: () => void };

export function QueuedBubble(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const host = ChatHostContext();
  const value = computed<ItemView | undefined>((previous: ItemView | undefined) => scope.queued().find((item) => item.itemId === props.itemId) ?? previous);
  const catalog = ThreadCatalog();
  const parts = computed(() => messageParts(value()?.text ?? "", scope.envId() ?? "", value()?.selectionContext, catalog?.invocations(), value()?.attachments, scope.threadId(), host));
  const media = computed(() => rowAttachments(parts(), value()?.attachments));
  const edit = signal<string>();
  const references = computed<DraftReferences>(() => {
    const inline = new Map(parts().flatMap(part => part.kind === "attachment" ? [[part.token, part.render] as const] : []));
    return {
      offsets: new Set((value()?.selectionContext ?? []).flatMap(record => record.offsets)),
      render: (token: string) => inline.get(token)?.(),
    };
  });
  const thread = scope.thread;
  const online = () => isOnline(scope.envId() ?? "");
  const busy = () => thread()?.busy === true;
  const compacts = () => isCompactCommand(value()?.text ?? "");
  const target = () => {
    const current = thread();
    const next = value()?.selection;
    if (!current || !next) return undefined;
    const agent = agentOf(next.agentId, current.envId);
    return { sameAgent: next.agentId === current.agentId, name: modelName(agent, next.modelId) || agent?.name || next.agentId };
  };
  const briefed = () => !!value()?.delegatedBy;
  const slotted = () => (thread()?.awaitingSlot ? thread() : undefined);
  const words = () => (
    <MessageText parts={parts()} references={messageReferences(scope)} hostLinks={webLinks(scope.selection())} onLinkPress={(url, modifiers) => openLink(url, modifiers, scope.thread())} />
  );
  const state = () => {
    const waiting = slotted();
    if (waiting) return host.waitsFor(waiting);
    const text = busy() ? t("delegation.queued") : t("queue.pending");
    const next = target();
    return next ? `${text} · ${next.name}` : text;
  };
  const canSteer = () => thread()?.status === "running" && scope.steerable() && !compacts() && target()?.sameAgent !== false;
  const act = async (action: QueueAction) => {
    const target = scope.selection();
    const itemId = props.itemId;
    if (!target || !online()) return;
    const slot = pressedSlot();
    const typed = action === "edit" ? edit() : undefined;
    const answer = updateQueued(target, itemId, action, typed);
    if (typed !== undefined) edit.set(undefined);
    const withdraw = action === "remove" && canRestoreQueued(target.envId) ? offerUndo({
      key: "queue",
      icon: "trash",
      text: (count) => count > 1 ? t("notice.queue.many", { count }) : t("notice.queue.one"),
      undo: () => void reportAsync(updateQueued(target, itemId, "restore")),
    }) : undefined;
    const result = await answer;
    if (result.ok) return;
    withdraw?.();
    if (typed !== undefined && props.itemId === itemId && edit() === undefined) edit.set(typed);
    report(result, failureText, slot);
  };
  const invalid = () => {
    const text = edit()?.trim() ?? "";
    return !text || sideQuestion(text) !== null || isClearCommand(text) || isCompactCommand(text);
  };
  watch(computed(() => props.itemId), () => edit.set(undefined));
  const disabled = () => !online();
  const actions = computed((): QueuedAction[] => briefed() ? [] : [
    ...(!busy() || canSteer() ? [{
      id: "send", icon: busy() ? "steer" as const : "arrow-up" as const, label: busy() ? t("composer.steerMessage") : t("composer.send"), title: busy() ? t("composer.steerMessage") : t("composer.send"), run: () => void act(busy() ? "steer" : "send"),
    }] : []),
    ...(value()?.text && !compacts() ? [{ id: "edit", icon: "rename" as const, label: t("edit.message"), title: t("queue.edit"), run: () => edit.set(value()?.text) }] : []),
    { id: "remove", icon: "trash", label: t("menu.remove"), title: t("queue.remove"), run: () => void act("remove") },
  ]);
  const text = () => value()?.text ?? "";
  const rows = () => slotted() ? [] : actions();
  return (
    <View testID={scopedTestId(scope, "queued-message")} class="group w-full">
      <Morph class="w-full" tint={bubbleTint} open={edit() !== undefined} identity={props.itemId} rest={(surface) => (
        <View class="w-full items-end">
          <If when={briefed() ? host.briefedBy(thread()) : undefined}>{(text) => <View class="pb-1"><Txt size="small" tone="4">{text()}</Txt></View>}</If>
          <SelectionArea class="items-end">
            {(selected) => (
              <ContextMenu area open={text() || rows().length ? undefined : false} trigger={<View class="min-w-0 max-w-[86%] items-end gap-1 opacity-60">
                <If when={media().length > 0}>
                  <MessageAttachments
                    envId={scope.envId() ?? ""}
                    threadId={scope.threadId() ?? ""}
                    attachments={media()}
                    selections={browserNote(value()?.selectionContext)}
                    testID={scopedTestId(scope, `attachments-${props.itemId}`)}
                  />
                </If>
                <If when={text()}>
                  <View ref={surface} class={bubbleFrame}>
                    <If when={briefed()} else={words()}><Brief identity={props.itemId}>{words()}</Brief></If>
                  </View>
                </If>
              </View>}>
                <If when={untracked(text)}>
                  <MenuItem icon="copy" label={t("thread.copy")} testID={scopedTestId(scope, "queue-menu-copy")} onSelect={() => copyText(selected() || text(), "text")} />
                </If>
                <Each of={untracked(rows)} key={(action) => action.id}>
                  {(action) => <MenuItem icon={action().icon} label={action().label} testID={scopedTestId(scope, `queue-menu-${action().id}`)} disabled={disabled()} onSelect={action().run} />}
                </Each>
              </ContextMenu>
            )}
          </SelectionArea>
          <BubbleActions testID={scopedTestId(scope, `queue-actions-${props.itemId}`)}>
            <Txt size="small" tone="4" lines={1} testID={scopedTestId(scope, "queue-state")}>{state()}</Txt>
            <If when={!slotted()} else={
              <Button size="small" testID={scopedTestId(scope, "queue-start")} label={t("workstream.chat.startNow")} disabled={disabled()} onPress={() => void act("send")} />
            }>
              <Each of={actions()} key={(action) => action.id}>
                {(action) => <IconButton testID={scopedTestId(scope, `queue-${action().id}`)} icon={action().icon} tip={{ placement: "bottom" }}
                  label={action().title} disabled={disabled()} onPress={action().run} />}
              </Each>
            </If>
          </BubbleActions>
        </View>
      )}>
        {() => (
          <QueuedComposer open={edit() !== undefined} draft={edit() ?? ""} references={references()} disabled={disabled() || invalid()}
            onChange={edit.set} onSave={() => void act("edit")} onClose={() => edit.set(undefined)} />
        )}
      </Morph>
    </View>
  );
}
