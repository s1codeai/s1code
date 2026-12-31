import { computed, View } from "nsh";
import { formatAge } from "../../i18n/format";
import type { ThreadView } from "../../store/types";
import { Txt } from "../../ui/Txt";
import { StatusGlyph } from "../sidebar/StatusGlyph";
import { rowState, sidebarNow, type RowState } from "../sidebar/view";

const shownStates = new Set<RowState>(["attention", "error", "working", "waiting", "unread"]);

export function SideChatState(props: { thread: ThreadView }) {
  const state = computed(() => {
    const current = rowState(props.thread);
    return shownStates.has(current) ? current : undefined;
  });
  return (
    <View class="shrink-0 flex-row items-center gap-1.5">
      <If when={state()}>{(value) => <StatusGlyph state={value()} needsYou={props.thread.waitingOnUser} />}</If>
      <Txt size="small" tone="3" lines={1} tabular>{formatAge(props.thread.updatedAt, sidebarNow(), "narrow")}</Txt>
    </View>
  );
}
