import { computed, type JSX } from "nsh";
import { AgentText } from "./AgentText";
import { Bubble, QueuedBubble } from "./Bubble";
import { heldRow, type RowPlace, type ShellRow } from "./display";
import { HandoffCard } from "./Handoff";
import { ChatHostContext } from "./host";
import { HtmlRenderBlock } from "./HtmlRenderBlock";
import { LinkCard } from "./LinkCard";
import { MessageSlot } from "./MessageStatus";
import { MoveDivider } from "./MoveDivider";
import { PlanCard } from "./PlanCard";
import { itemKey, type PartRow } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { ContextRule, ExploredStep, ItemStep, ThinkingStep } from "./Steps";
import { SubagentGroup, SubagentRow } from "./Subagents";
import { WorktreeSetup } from "./WorktreeSetup";

function ShownFile(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const host = ChatHostContext();
  const own = computed(() => host.ownsFiles(scope.thread()));
  return <If when={own()} else={<HtmlRenderBlock itemId={props.itemId} />}>{host.files([props.itemId])}</If>;
}

export function drawPart(kind: PartRow["kind"], row: () => ShellRow, { scope, fresh, bound }: RowPlace): JSX.Element {
  const as = heldRow<PartRow>(kind, row);
  switch (kind) {
    case "worktreeSetup":
      return <MessageSlot><WorktreeSetup /></MessageSlot>;
    case "arrival":
      return <MoveDivider from={as<"arrival">().from} destination={scope.envId() ?? undefined} testID={scopedTestId(scope, "move-divider")} />;
    case "bubble":
      return <Bubble itemId={as<"bubble">().itemId} rowKey={as<"bubble">().key} setup={as<"bubble">().setup === true} fresh={fresh} bound={bound} />;
    case "queued":
      return <QueuedBubble itemId={as<"queued">().itemId} />;
    case "delegation":
      return <SubagentRow value={scope.item(as<"delegation">().itemId)} rowKey={as<"delegation">().key} />;
    case "delegates":
      return <SubagentGroup rowKey={as<"delegates">().key} itemIds={as<"delegates">().itemIds} open={as<"delegates">().open} />;
    case "step":
      return <ItemStep itemId={as<"step">().itemId} tail={as<"step">().tail === true} names={as<"step">().names} />;
    case "explored":
      return <ExploredStep rowKey={as<"explored">().groupKey} itemIds={as<"explored">().itemIds} open={as<"explored">().open} tail={as<"explored">().tail === true} />;
    case "text":
      return <AgentText itemId={as<"text">().itemId} footer={as<"text">().footer} bound={bound} />;
    case "plan":
      return <PlanCard itemId={as<"plan">().itemId} />;
    case "handoff":
      return <HandoffCard itemId={as<"handoff">().itemId} />;
    case "link":
      return <LinkCard itemId={as<"link">().itemId} />;
    case "render":
      return <ShownFile itemId={as<"render">().itemId} />;
    case "file":
      return <ShownFile itemId={as<"file">().itemId} />;
    case "compacting":
      return <ThinkingStep compacting />;
    case "rule":
      return <ContextRule itemId={as<"rule">().itemId} />;
  }
}

type StepRow = Extract<PartRow, { kind: "step" | "explored" }>;

export function unfoldStep(rows: () => ({ kind: string } | StepRow)[], itemId: string, open: (key: string) => void) {
  const isGroup = (row: { kind: string }): row is Extract<PartRow, { kind: "explored" }> => row.kind === "explored";
  const isStep = (row: { kind: string }): row is Extract<PartRow, { kind: "step" }> => row.kind === "step";
  const group = rows().find((row) => isGroup(row) && row.itemIds.includes(itemId));
  if (group && isGroup(group)) open(group.groupKey);
  if (rows().some((row) => isStep(row) && row.itemId === itemId)) open(itemKey(itemId));
}
