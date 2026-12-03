import { createMotion, Image, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration } from "../../i18n/format";
import { approvals, projectOf, type ContextResetReason, type ItemView } from "../../store/client";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { isExpanded, openFileInWorkbench, toggleExpanded } from "../shell/state";
import { answerSummary } from "../composer/questions";
import { describeItem, exploredSummary } from "./describe";
import { CodeText, CommandOutput, prettyStructured, ToolDetail } from "./ToolDetail";
import { DiffBlock } from "./DiffBlock";
import { relativePath } from "./paths";
import { itemKey } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { StepLine } from "./StepLine";

function stepIcon(value: ItemView): IconName {
  switch (value.kind) {
    case "execCommand": return "terminal";
    case "editDiff": return "diff";
    case "readSearch": return value.action === "search" ? "search" : value.action === "list" ? "folder" : "file";
    case "plan": return "plan";
    case "thought":
    case "question":
    case "userMsg": return "chat";
    case "system": return "alert-circle";
    default: return value.action === "fetch" ? "cloud" : "tool";
  }
}

function approvalFor(value: ItemView) {
  return approvals().find((approval) => approval.itemId === value.itemId);
}

function PlanList(props: { value: ItemView }) {
  return (
    <View class="gap-1">
      <Each of={props.value.entries} key="index">
        {(entry) => (
          <View class="flex-row items-center gap-2">
            <Icon
              name={entry().status === "completed" ? "check-circle" : entry().status === "inProgress" ? "loader" : "pending"}
              size={14}
              tone={entry().status === "pending" ? "4" : "2"}
            />
            <Txt size="step" tone={entry().status === "inProgress" ? "1" : "3"}>
              {entry().content}
            </Txt>
          </View>
        )}
      </Each>
    </View>
  );
}

function ReadResult(props: { value: ItemView }) {
  const scope = ThreadScopeContext();
  const root = () => projectOf(scope.thread())?.workspaceRoot;
  const showLocations = () => props.value.locations.length > 0 && (props.value.action !== "read" || !props.value.preview);
  return (
    <If when={showLocations()} else={<CodeText text={props.value.preview.replace(/\n$/, "")} />}>
      <Each of={props.value.locations} key="index">
        {(location) => {
          const path = () => relativePath(location().path, root());
          const label = () => (location().line == null ? path() : t("detail.location", { path: path(), line: location().line }));
          const canOpen = () => !path().startsWith("/");
          return (
            <If when={canOpen()} else={<CodeText text={label()} />}>
              <Pressable
                shape="inline"
                label={label()}
                onPress={() => openFileInWorkbench(path(), location().line ?? undefined)}
              >
                <Txt size="code" tone="2" hoverTone="1">
                  {label()}
                </Txt>
              </Pressable>
            </If>
          );
        }}
      </Each>
    </If>
  );
}

function GenericDetail(props: { value: ItemView }) {
  const formatted = () => prettyStructured(props.value.preview).replace(/\n$/, "");
  return (
    <View class="gap-2">
      <If when={props.value.images.length > 0}>
        <View class="gap-1.5" testID="tool-image">
          <Each of={props.value.images} key="index">
            {(image) => (
              <Image
                src={image().src}
                class="max-h-[240px] w-full rounded-md"
                style={{ objectFit: "contain" }}
              />
            )}
          </Each>
          <Txt size="small" tone="4">
            {props.value.images[0]?.mimeType ?? t("detail.image")}
          </Txt>
        </View>
      </If>
      <If when={formatted().length > 0}>
        <CodeText text={formatted()} />
      </If>
    </View>
  );
}

function Detail(props: { value: ItemView }) {
  const kind = () => props.value.kind;
  const hasOutput = () => !!(props.value.outputHead || props.value.outputTail || props.value.omittedBytes);
  const awaitingOutput = () => kind() === "execCommand" && !hasOutput() &&
    (props.value.status === "pending" || props.value.status === "running");
  return (
    <If when={kind() !== "userMsg" && !awaitingOutput()}>
      <ToolDetail follow={kind() === "execCommand" && props.value.status === "running" ? props.value.outputHead + props.value.outputTail : undefined}>
        <If when={kind() === "thought"}>
          <Txt size="step" tone="3">{props.value.text}</Txt>
        </If>
        <If when={kind() === "plan"}><PlanList value={props.value} /></If>
        <If when={kind() === "readSearch"}><ReadResult value={props.value} /></If>
        <If when={kind() === "generic"}><GenericDetail value={props.value} /></If>
        <If when={kind() === "editDiff"}><DiffBlock hunks={props.value.hunks} /></If>
        <If when={kind() === "execCommand"}>
          <If when={hasOutput()} else={<Txt size="small" tone="3">{t("detail.noOutput")}</Txt>}>
            <CommandOutput head={props.value.outputHead} tail={props.value.outputTail} omitted={props.value.omittedBytes} />
          </If>
        </If>
        <If when={kind() === "question"}><Txt size="small" tone="3">{answerSummary(props.value)}</Txt></If>
      </ToolDetail>
    </If>
  );
}

export function ItemStep(props: { itemId: string; nested: boolean }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  return (
    <If when={value()}>
      {(current) => {
        const approval = () => approvalFor(current());
        const automatic = () => current().kind === "execCommand"
          ? current().status === "running"
          : current().kind === "plan" && scope.turns().some((turn) => turn.turnId === current().turnId && turn.endedAt == null);
        const key = () => automatic() ? `live:${itemKey(props.itemId)}` : itemKey(props.itemId);
        const open = () => automatic() !== isExpanded(scope.threadId(), key());
        const text = () => describeItem(current(), approval(), open());
        return (
          <View class="relative w-full">
            <If when={props.nested}>
              <View class="absolute -top-0.5 bottom-0 left-0 w-px bg-line-1" />
            </If>
            <StepLine
              testID={scopedTestId(scope, `step-${props.itemId}`)}
              icon={stepIcon(current())}
              text={text()}
              revealObject
              open={open() && text().expandable}
              onToggle={text().expandable ? () => toggleExpanded(scope.threadId(), key()) : undefined}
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
  const scope = ThreadScopeContext();
  const values = () => props.itemIds.map((id) => scope.item(id)).filter((value): value is ItemView => value !== undefined);
  return (
    <StepLine
      testID={scopedTestId(scope, "trace-segment")}
      icon="tool"
      text={props.open ? { verb: t("explore.tools"), live: false, expandable: true } : exploredSummary(values())}
      open={props.open}
      onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
    />
  );
}

export function WorkedStep(props: { rowKey: string; durationMs: number; arriving: boolean; open: boolean }) {
  const scope = ThreadScopeContext();
  const motion = createMotion({ enter: props.arriving
    ? { duration: 220, keyframes: { opacity: [0, 1] } }
    : undefined });
  return (
    <View style={motion.style}>
      <StepLine
        testID={scopedTestId(scope, "worked")}
        text={{ verb: t("step.worked"), object: formatDuration(props.durationMs), live: false, expandable: true }}
        open={props.open}
        onToggle={() => toggleExpanded(scope.threadId(), props.rowKey)}
      />
    </View>
  );
}

export function ThinkingStep() {
  const scope = ThreadScopeContext();
  return (
    <StepLine testID={scopedTestId(scope, "thinking")} text={{ verb: t("step.thinking"), live: true, expandable: false }} />
  );
}

const resetTexts: Record<ContextResetReason, () => string> = {
  userRequested: () => t("thread.newContext"),
  resumeFailed: () => t("thread.newContextResumeFailed"),
};

export function ContextRule(props: { itemId: string }) {
  const scope = ThreadScopeContext();
  const reason = () => scope.item(props.itemId)?.resetReason ?? "userRequested";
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
