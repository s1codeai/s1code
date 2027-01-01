import { computed, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { draftsChanged, requestDraftFocus } from "../../shared/drafts";
import { report } from "../../shared/feedback";
import { openSideChat } from "../../shared/panes";
import { threadOf } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { ResultFormat, SelectionContextView } from "../../store/types";
import { Mention, type MentionKind } from "../../ui/Mention";
import { ContextMenu, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { ResultContext, type ResultQuote } from "../../ui/Result";
import { Txt } from "../../ui/Txt";
import { ThreadScopeContext } from "../thread/scope";
import { ResultJump } from "../thread/resultNavigation";
import { isSideChat } from "../workbench/actions";
import { TextItems } from "../workbench/SelectionMenu";

const kinds: Record<ResultFormat, MentionKind> = {
  code: "code",
  table: "table",
  mermaid: "diagram",
  command: "command",
  output: "output",
  diff: "diff",
  text: "text",
  html: "html",
};

type ResultReference = { label: string; contextId: string; draftKey?: string | null; record?: SelectionContextView };

export function createResultReference(props: ResultReference) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const jump = ResultJump();
  const context = computed(() => {
    if (props.record) return props.record;
    return props.draftKey ? composerDrafts.contexts(props.draftKey).find(item => item.contextId === props.contextId) : undefined;
  });
  const elsewhere = () => {
    const id = context()?.sourceThreadId;
    return id && id !== scope.threadId() ? id : undefined;
  };
  const kind = () => {
    if (elsewhere()) return "thread";
    const format = context()?.resultFormat;
    return format ? kinds[format] : "text";
  };
  let trigger: ViewRef | undefined;
  const preview = () => {
    if (!host) return;
    const key = props.draftKey;
    const id = props.contextId;
    const record = context();
    if (!record) return report({ ok: false, code: "invalidParams" });
    const remove = () => {
      if (!key || !composerDrafts.removeContext(key, id)) return report({ ok: false, code: "invalidParams" });
      draftsChanged();
      requestDraftFocus(key);
    };
    host.open({
      testID: "result-reference-preview",
      title: record.title,
      trigger,
      remove: props.record ? undefined : remove,
      render: () => (
        <View selectable class="w-full">
          <Txt tone="2" size="code">{record.excerpt}</Txt>
        </View>
      ),
    });
  };
  const again = (take: ((quote: ResultQuote) => void) | undefined) => {
    const { record } = props;
    return record && take && (() => take({ itemId: record.sourceItemId ?? "", title: record.title, value: record.excerpt, format: record.resultFormat ?? "text" }));
  };
  const locate = () => {
    const record = context();
    const other = elsewhere();
    if (other) {
      const thread = threadOf(other, scope.envId() ?? undefined);
      if (!thread || !isSideChat(thread) || thread.archived) return preview();
      return openSideChat(thread.threadId, thread.envId, thread.parentThreadId);
    }
    if (!jump || !record?.sourceItemId || !record.resultFormat) return preview();
    jump.set({ itemId: record.sourceItemId, format: record.resultFormat, excerpt: record.excerpt, fallback: preview });
  };
  const items = () => (
    <>
      <MenuItem icon="file" label={t("result.snapshot")} testID="result-snapshot" onSelect={preview} />
      <MenuSeparator />
      <TextItems selected={() => context()?.excerpt ?? ""} chat={again(host?.quote)} side={again(host?.aside)} testID="result-chip" />
    </>
  );
  return { kind, locate, items, ref: (button: ViewRef) => { trigger = button; } };
}

export function ResultChip(props: ResultReference) {
  const { kind, locate, items, ref } = createResultReference(props);
  return (
    <ContextMenu trigger={
      <Pressable label={props.label} shape="inline" testID={props.record ? "sent-result" : "draft-result"} buttonRef={ref} onPress={locate}>
        <Mention kind={kind()} place={props.record ? "message" : "composer"} label={props.label} copyText={props.label} />
      </Pressable>
    }>
      {items()}
    </ContextMenu>
  );
}
