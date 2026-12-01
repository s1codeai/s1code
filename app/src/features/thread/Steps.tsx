import { View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration } from "../../i18n/format";
import { approvals, currentThreadId, item, projectOf, currentThread, type ContextResetReason, type ItemView } from "../../store/client";
import { Txt } from "../../ui/Txt";
import { isExpanded, toggleExpanded } from "../shell/state";
import { answerSummary } from "../composer/questions";
import { describeItem, exploredSummary } from "./describe";
import { CodeText, CommandOutput, DetailBox, Note } from "./DetailBox";
import { DiffBlock } from "./DiffBlock";
import { relativePath } from "./paths";
import { itemKey } from "./rows";
import { StepLine } from "./StepLine";

function approvalFor(value: ItemView) {
  return approvals().find((approval) => approval.itemId === value.itemId);
}

function PlanList(props: { value: ItemView }) {
  return (
    <Note>
      <View class="gap-1">
        <Each of={props.value.entries} key="index">
          {(entry) => (
            <View class="flex-row items-center gap-2">
              <View
                class="size-[11px] shrink-0 rounded-full border-[1.5px]"
                classList={{
                  "border-fg-4": entry().status === "pending",
                  "border-fg-1 border-t-transparent animate-spin": entry().status === "inProgress",
                  "border-success bg-success": entry().status === "completed",
                }}
              />
              <Txt size="step" tone={entry().status === "inProgress" ? "1" : "3"}>
                {entry().content}
              </Txt>
            </View>
          )}
        </Each>
      </View>
    </Note>
  );
}

function SearchMatches(props: { value: ItemView; root?: string }) {
  return (
    <DetailBox>
      <If
        when={props.value.locations.length > 0}
        else={<CodeText text={props.value.preview} />}
      >
        <Each of={props.value.locations} key="index">
          {(location) => (
            <CodeText
              tone="2"
              text={
                location().line != null
                  ? t("detail.location", { path: relativePath(location().path, props.root), line: location().line })
                  : relativePath(location().path, props.root)
              }
            />
          )}
        </Each>
      </If>
    </DetailBox>
  );
}

function Detail(props: { value: ItemView }) {
  const root = () => projectOf(currentThread())?.workspaceRoot;
  return (
    <>
      <If when={props.value.kind === "thought"}>
        <Note>
          <Txt size="step" tone="3">
            {props.value.text}
          </Txt>
        </Note>
      </If>
      <If when={props.value.kind === "plan"}>
        <PlanList value={props.value} />
      </If>
      <If when={props.value.kind === "readSearch" && props.value.action === "read"}>
        <DetailBox>
          <CodeText text={props.value.preview.replace(/\n$/, "")} />
        </DetailBox>
      </If>
      <If when={props.value.kind === "readSearch" && props.value.action !== "read"}>
        <SearchMatches value={props.value} root={root()} />
      </If>
      <If when={props.value.kind === "editDiff"}>
        <DetailBox flush>
          <DiffBlock hunks={props.value.hunks} />
        </DetailBox>
      </If>
      <If when={props.value.kind === "execCommand"}>
        <DetailBox follow={props.value.status === "running" ? props.value.outputHead + props.value.outputTail : undefined}>
          <CommandOutput
            command={props.value.command}
            head={props.value.outputHead}
            tail={props.value.outputTail}
            omitted={props.value.omittedBytes}
          />
        </DetailBox>
      </If>
      <If when={props.value.kind === "userMsg"}>
        <Note>
          <Txt size="small" tone="3">
            {props.value.text}
          </Txt>
        </Note>
      </If>
      <If when={props.value.kind === "question"}>
        <Note>
          <Txt size="small" tone="3">
            {answerSummary(props.value)}
          </Txt>
        </Note>
      </If>
      <If when={props.value.kind === "delegation"}>
        <Note>
          <Txt size="small" tone="3">
            {props.value.conclusion ?? props.value.target}
          </Txt>
        </Note>
      </If>
    </>
  );
}

export function ItemStep(props: { itemId: string; nested: boolean }) {
  const value = () => item(props.itemId);
  return (
    <If when={value()}>
      {(current) => {
        const approval = () => approvalFor(current());
        const text = () => describeItem(current(), approval());
        const forced = () => current().kind === "execCommand" && current().status === "running";
        const open = () => forced() || isExpanded(currentThreadId(), itemKey(props.itemId));
        return (
          <View class="w-full" classList={{ "pl-3": props.nested }}>
            <StepLine
              testID={`step-${props.itemId}`}
              text={text()}
              open={open() && text().expandable}
              onToggle={text().expandable && !forced() ? () => toggleExpanded(currentThreadId(), itemKey(props.itemId)) : undefined}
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
      testID={`explored-${props.itemIds[0]}`}
      text={exploredSummary(values())}
      open={props.open}
      onToggle={() => toggleExpanded(currentThreadId(), props.rowKey)}
    />
  );
}

export function WorkedStep(props: { rowKey: string; durationMs: number; open: boolean }) {
  return (
    <StepLine
      testID="worked"
      head
      text={{ verb: t("step.worked"), object: formatDuration(props.durationMs), live: false, expandable: true }}
      open={props.open}
      onToggle={() => toggleExpanded(currentThreadId(), props.rowKey)}
    />
  );
}

export function ThinkingStep() {
  return (
    <View class="min-h-[22px] flex-row items-center gap-2">
      <Txt size="step" tone="3" pulse testID="thinking">
        {t("step.thinking")}
      </Txt>
    </View>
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
