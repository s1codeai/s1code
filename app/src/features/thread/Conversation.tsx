import { computed, List, View } from "nsh";
import { currentItemIds, currentThreadId, currentTurns, item, loadOlder } from "../../store/client";
import { isCompact, isNarrow } from "../../ui/layout";
import { isExpanded } from "../shell/state";
import { AgentText } from "./AgentText";
import { Bubble } from "./Bubble";
import { FileList } from "./FileList";
import { PlanCard } from "./PlanCard";
import { Footer } from "./Footer";
import { buildRows, type Gap, type Row } from "./rows";
import { ContextRule, ExploredStep, ItemStep, ThinkingStep, WorkedStep } from "./Steps";

type RowOf<K extends Row["kind"]> = Extract<Row, { kind: K }>;

function rowBody(kind: Row["kind"], row: () => Row) {
  let last = row();
  const as = <K extends Row["kind"]>() => {
    const value = row();
    if (value && value.kind === kind) last = value;
    return last as RowOf<K>;
  };
  switch (kind) {
    case "bubble":
      return <Bubble itemId={as<"bubble">().itemId} />;
    case "worked":
      return <WorkedStep rowKey={as<"worked">().key} durationMs={as<"worked">().durationMs} open={as<"worked">().open} />;
    case "step":
      return <ItemStep itemId={as<"step">().itemId} nested={as<"step">().nested} />;
    case "explored":
      return <ExploredStep rowKey={as<"explored">().key} itemIds={as<"explored">().itemIds} open={as<"explored">().open} />;
    case "text":
      return <AgentText itemId={as<"text">().itemId} />;
    case "plan":
      return <PlanCard itemId={as<"plan">().itemId} />;
    case "thinking":
      return <ThinkingStep />;
    case "footer":
      return <Footer itemId={as<"footer">().itemId} endedAt={as<"footer">().endedAt} />;
    case "files":
      return <FileList files={as<"files">().files} />;
    case "rule":
      return <ContextRule />;
  }
}

function RowView(props: { row: () => Row }) {
  const kind = computed<Row["kind"]>((previous) => props.row()?.kind ?? previous ?? "thinking");
  const gap = computed<Gap>((previous) => props.row()?.gap ?? previous ?? "none");
  return (
    <View
      class="w-full max-w-[720px] self-center"
      classList={{
        "px-[22px]": !isCompact() && !isNarrow(),
        "px-4": isCompact(),
        "px-3": isNarrow(),
        "pt-[2px]": gap() === "step",
        "pt-[14px]": gap() === "block",
        "pt-[10px]": gap() === "tight",
      }}
    >
      {() => rowBody(kind(), props.row)}
    </View>
  );
}

export function Conversation() {
  const rows = computed(() =>
    buildRows({
      ids: currentItemIds(),
      item,
      turns: currentTurns(),
      isOpen: (key) => isExpanded(currentThreadId(), key),
    }),
  );
  return (
    <List
      testID="conversation"
      each={rows()}
      keyExtractor={(row) => row.key}
      alignment="bottom"
      estimatedItemSize={32}
      onLoadMoreAtStart={() => void loadOlder()}
      contentClass="pt-2.5 pb-[26px]"
      class="flex-1"
    >
      {(row) => <RowView row={row} />}
    </List>
  );
}
