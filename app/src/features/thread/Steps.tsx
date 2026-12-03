import { createMotion, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration } from "../../i18n/format";
import { approvals, currentThreadId, currentTurns, item, type ContextResetReason, type ItemView } from "../../store/client";
import type { IconName } from "../../ui/icons";
import { Txt } from "../../ui/Txt";
import { isExpanded, toggleExpanded } from "../shell/state";
import { answerSummary } from "../composer/questions";
import { describeItem, exploredSummary } from "./describe";
import { itemKey } from "./rows";
import { StepLine } from "./StepLine";
import { ToolDetail } from "./ToolDetail";
import { ToolView } from "./ToolView";

function stepIcon(value: ItemView): IconName {
  switch (value.kind) {
    case "execCommand": return "terminal";
    case "editDiff": return "diff";
    case "readSearch": return value.action === "search" ? "search" : "folder-open";
    case "plan": return "menu";
    case "thought":
    case "question":
    case "userMsg": return "chat";
    case "system": return "alert-circle";
    default: return value.action === "fetch" ? "cloud" : "cube";
  }
}

function approvalFor(value: ItemView) {
  return approvals().find((approval) => approval.itemId === value.itemId);
}

function Detail(props: { value: ItemView }) {
  const kind = () => props.value.kind;
  const hasOutput = () => !!(props.value.outputHead || props.value.outputTail || props.value.omittedBytes);
  const awaitingOutput = () => kind() === "execCommand" && !hasOutput() &&
    (props.value.status === "pending" || props.value.status === "running");
  return (
    <If when={kind() !== "userMsg" && !awaitingOutput()}>
      <If when={kind() === "thought"}>
        <ToolDetail>
          <Txt size="step" tone="3">{props.value.text}</Txt>
        </ToolDetail>
      </If>
      <If when={kind() === "question"}>
        <ToolDetail>
          <Txt size="small" tone="3">{answerSummary(props.value)}</Txt>
        </ToolDetail>
      </If>
      <If when={kind() === "plan" || kind() === "readSearch" || kind() === "generic" || kind() === "editDiff" || kind() === "execCommand" || kind() === "delegation"}>
        <ToolView item={props.value} />
      </If>
    </If>
  );
}

export function ItemStep(props: { itemId: string; nested: boolean }) {
  const value = () => item(props.itemId);
  return (
    <If when={value()}>
      {(current) => {
        const approval = () => approvalFor(current());
        const automatic = () => current().kind === "execCommand"
          ? current().status === "running"
          : current().kind === "plan" && currentTurns().some((turn) => turn.turnId === current().turnId && turn.endedAt == null);
        const key = () => automatic() ? `live:${itemKey(props.itemId)}` : itemKey(props.itemId);
        const open = () => automatic() !== isExpanded(currentThreadId(), key());
        const text = () => describeItem(current(), approval(), open());
        return (
          <View class="relative w-full">
            <If when={props.nested}>
              <View class="absolute -top-0.5 bottom-0 left-0 w-px bg-line-1" />
            </If>
            <StepLine
              testID={`step-${props.itemId}`}
              icon={stepIcon(current())}
              text={text()}
              revealObject
              open={open() && text().expandable}
              onToggle={text().expandable ? () => toggleExpanded(currentThreadId(), key()) : undefined}
            />
            <If when={open() && text().expandable}>
              <Detail value={current()} />
            </If>
          </View>
        );
      }}
    </If>
  );
}

export function ExploredStep(props: { rowKey: string; itemIds: string[]; open: boolean }) {
  const values = () => props.itemIds.map((id) => item(id)).filter((value): value is ItemView => value !== undefined);
  return (
    <StepLine
      testID="trace-segment"
      icon="menu"
      text={props.open ? { verb: t("explore.tools"), live: false, expandable: true } : exploredSummary(values())}
      open={props.open}
      onToggle={() => toggleExpanded(currentThreadId(), props.rowKey)}
    />
  );
}

export function WorkedStep(props: { rowKey: string; durationMs: number; arriving: boolean; open: boolean }) {
  const motion = createMotion({ enter: props.arriving
    ? { duration: 220, keyframes: { opacity: [0, 1] } }
    : undefined });
  return (
    <View style={motion.style}>
      <StepLine
        testID="worked"
        text={{ verb: t("step.worked"), object: formatDuration(props.durationMs), live: false, expandable: true }}
        open={props.open}
        onToggle={() => toggleExpanded(currentThreadId(), props.rowKey)}
      />
    </View>
  );
}

export function ThinkingStep() {
  return (
    <StepLine testID="thinking" text={{ verb: t("step.thinking"), live: true, expandable: false }} />
  );
}

const resetTexts: Record<ContextResetReason, () => string> = {
  userRequested: () => t("thread.newContext"),
  resumeFailed: () => t("thread.newContextResumeFailed"),
};

export function ContextRule(props: { itemId: string }) {
  const reason = () => item(props.itemId)?.resetReason ?? "userRequested";
  return (
    <View class="flex-row items-center gap-3">
      <View class="h-px flex-1 bg-line-1" />
      <Txt size="small" tone="4">
        {resetTexts[reason()]()}
      </Txt>
      <View class="h-px flex-1 bg-line-1" />
    </View>
  );
}
