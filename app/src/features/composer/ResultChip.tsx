import { computed, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { draftsChanged, requestDraftFocus } from "../../shared/drafts";
import { report } from "../../shared/feedback";
import { openSideChat } from "../../shared/panes";
import { threadOf } from "../../store/session";
import { composerDrafts } from "../../store/threads";
import type { ResultFormat, SelectionContextView } from "../../store/types";
import { Mention, type MentionKind } from "../../ui/Mention";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { ResultContext } from "../../ui/Result";
import { Txt } from "../../ui/Txt";
import { ThreadScopeContext } from "../thread/scope";
import { ResultJump } from "../thread/resultNavigation";
import { isSideChat } from "../workbench/actions";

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

export function ResultChip(props: { label: string; contextId: string; record?: SelectionContextView }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const jump = ResultJump();
  const context = computed(() => {
    if (props.record) return props.record;
    const target = scope.selection();
    if (!target) return undefined;
    const key = composerDrafts.key(target.envId, target.threadId);
    return composerDrafts.contexts(key).find(item => item.contextId === props.contextId);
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
    const target = scope.selection();
    if (!target || !host) return;
    const key = composerDrafts.key(target.envId, target.threadId);
    const id = props.contextId;
    const record = context();
    if (!record) return report({ ok: false, code: "invalidParams" });
    const remove = () => {
      if (!composerDrafts.removeContext(key, id)) return report({ ok: false, code: "invalidParams" });
      draftsChanged();
      requestDraftFocus(target);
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
  return (
    <ContextMenu trigger={
      <Pressable label={props.label} shape="inline" testID={props.record ? "sent-result" : "draft-result"}
        buttonRef={button => { trigger = button; }} onPress={locate}>
        <Mention kind={kind()} place={props.record ? "message" : "composer"} label={props.label} copyText={props.label} />
      </Pressable>
    }>
      <MenuItem label={t("result.snapshot")} testID="result-snapshot" onSelect={preview} />
    </ContextMenu>
  );
}
