import { createMotion, effect, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatDuration, tn } from "../../i18n/format";
import { approvals, currentItemIds, currentThreadId, currentTurns, item, projectOf, currentThread, type ContextResetReason, type ItemView } from "../../store/client";
import { Icon } from "../../ui/Icon";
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
              <Icon
                name={entry().status === "completed" ? "check-circle" : entry().status === "inProgress" ? "loader" : "dashed-circle"}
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
      <If when={(props.value.kind === "readSearch" && props.value.action === "read") || props.value.kind === "generic"}>
        <DetailBox>
          <CodeText text={props.value.preview.replace(/\n$/, "")} />
        </DetailBox>
      </If>
      <If when={props.value.kind === "readSearch" && props.value.action !== "read"}>
        <SearchMatches value={props.value} root={root()} />
      </If>
      <If when={props.value.kind === "editDiff"}>
        <DetailBox flush>
          <View class="px-3 pt-2">
            <Txt size="small" tone="2" lines={1}>
              {relativePath(props.value.newPath ?? props.value.path, root())}
            </Txt>
          </View>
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
        const automatic = () => current().kind === "execCommand"
          ? current().status === "running"
          : current().kind === "plan" && currentTurns().some((turn) => turn.turnId === current().turnId && turn.endedAt == null);
        const key = () => automatic() ? `live:${itemKey(props.itemId)}` : itemKey(props.itemId);
        const open = () => automatic() !== isExpanded(currentThreadId(), key());
        return (
          <View class="relative w-full" classList={{ "pl-3.5": props.nested }}>
            <If when={props.nested}>
              <View class="absolute -top-0.5 bottom-0 left-0.5 w-px bg-line-1" />
            </If>
            <StepLine
              testID={`step-${props.itemId}`}
              nested={props.nested}
              text={text()}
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
  const turn = () => currentTurns().find((entry) => entry.turnId === values()[0]?.turnId);
  const label = () => exploredSummary(values(), approvals().find((approval) => approval.itemId &&
    props.itemIds.includes(approval.itemId)), turn()?.endedAt != null);
  const livePlan = () => {
    const current = turn();
    const ids = currentItemIds();
    if (!current || current.endedAt != null || ids.at(-1) !== props.itemIds.at(-1)) return undefined;
    for (let index = ids.length - 1; index >= 0; index--) {
      const id = ids[index];
      const value = id ? item(id) : undefined;
      if (!value || value.turnId !== current.turnId) break;
      if (value.kind === "plan") {
        const nested = props.open && props.itemIds.includes(value.itemId);
        return !nested && value.entries.some((entry) => entry.status !== "completed") ? value : undefined;
      }
    }
    return undefined;
  };
  const seconds = signal(0);
  effect(() => {
    const first = values()[0];
    if (!label().live || !first) return;
    const tick = () => seconds.set(Math.max(0, Math.floor((Date.now() - first.createdAt) / 1000)));
    tick();
    const timer = setInterval(tick, 1000);
    return () => clearInterval(timer);
  });
  const text = () => {
    const current = label();
    const elapsed = current.live && !current.trailer && seconds() > 0 ? t("time.seconds", { s: seconds() }) : undefined;
    if (props.open) {
      return {
        verb: tn("explore.steps", props.itemIds.length),
        trailer: current.trailerTone === "destructive" ? current.trailer : elapsed,
        trailerTone: current.trailerTone === "destructive" ? current.trailerTone : undefined,
        live: false,
        expandable: true,
      };
    }
    return elapsed ? { ...current, trailer: elapsed } : current;
  };
  return (
    <View class="w-full">
      <If when={livePlan()}>
        {(plan) => {
          const motion = createMotion({ enter: { duration: 180, keyframes: { opacity: [0, 1] } } });
          return <View style={motion.style}><PlanList value={plan()} /></View>;
        }}
      </If>
      <StepLine
        testID="trace-segment"
        text={text()}
        open={props.open}
        onToggle={() => toggleExpanded(currentThreadId(), props.rowKey)}
      />
    </View>
  );
}

export function WorkedStep(props: { rowKey: string; durationMs: number; failures: number; arriving: boolean; open: boolean }) {
  const motion = createMotion({ enter: props.arriving
    ? { duration: 220, keyframes: { opacity: [0, 1] } }
    : undefined });
  return (
    <View style={motion.style}>
      <StepLine
        testID="worked"
        text={{
          verb: t("step.worked"), object: formatDuration(props.durationMs), live: false, expandable: true,
          trailer: !props.open && props.failures ? tn("explore.failed", props.failures) : undefined,
          trailerTone: "destructive",
        }}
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
