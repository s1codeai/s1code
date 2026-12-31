import { Canvas, computed, signal, token, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, formatElapsed, joinList, joinParts } from "../../i18n/format";
import { task, watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import { CopyIconButton } from "../../shared/CopyButton";
import { copyText } from "../../shared/feedback";
import { failureText } from "../../shared/failures";
import { agentKind, threadModelLabel } from "../../shared/models";
import { threadTitle } from "../../shared/names";
import { openSideChat } from "../../shared/panes";
import { threadKey, threadOf } from "../../store/session";
import { loadTurn } from "../../store/threads";
import type { ActionResult, ThreadView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { ResultContext } from "../../ui/Result";
import { errorStatus, StatusLine } from "../../ui/Status";
import { focusRing, rowHover } from "../../ui/styles";
import { HoverCard } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { WorkingDots } from "../../ui/WorkingDots";
import { prefs } from "../settings/prefs";
import { sidebarNow } from "../sidebar/view";
import { membersOf } from "../workbench/AgentCrew";
import type { CrewMember } from "../workbench/crew";
import { chatLine, outcomeLine, type ChatLine } from "../workstream/chatLine";
import { openPullRequestOf } from "../workstream/groups";
import { AgentText } from "./AgentText";
import { toggleExpanded } from "./expanded";
import { turnKey, type SentChat } from "./rows";
import { scopedTestId, ThreadScopeContext } from "./scope";
import { StepLine } from "./StepLine";
import { selectionTitle } from "./ThreadResults";

const ROW = 30;
const ELBOW = 18;
const TITLE = 340;
const TITLE_NARROW = 190;

const clock = (at: number) => {
  const mode = prefs().timeFormat;
  return formatClock(at, mode === "relative" ? "24h" : mode, sidebarNow());
};

export function TimeRule(props: { at: number }) {
  const scope = ThreadScopeContext();
  return (
    <View class="w-full flex-row items-center gap-3" testID={scopedTestId(scope, "time-rule")}>
      <View class="h-px flex-1 bg-line-1" />
      <Txt size="small" tone="4" tabular>{clock(props.at)}</Txt>
      <View class="h-px flex-1 bg-line-1" />
    </View>
  );
}

function openChat(project: ThreadView | undefined, threadId: string, envId?: string) {
  if (project) openSideChat(threadId, envId ?? project.envId, project.threadId, project.envId);
}

function Cause(props: { from: string[] }) {
  const scope = ThreadScopeContext();
  const project = () => scope.thread();
  const chats = () => props.from.flatMap((id) => threadOf(id, project()?.envId) ?? []);
  const names = () => joinList(chats().map(threadTitle));
  return (
    <If when={chats()[0]}>
      {(first) => (
        <View role="button" focusable accessibilityLabel={t("workstream.lead.from", { chats: names() })} testID={scopedTestId(scope, "said-from")}
          class={`group min-w-0 shrink flex-row items-center gap-1.5 ${corner.glyph} ${focusRing}`} onPress={() => openChat(project(), first().threadId, first().envId)}>
          <Canvas class="h-3 w-4 shrink-0" draw={(cx) => {
            cx.strokeStyle = token("line-2");
            cx.lineWidth = 1.5;
            cx.beginPath();
            cx.moveTo(3, 13);
            cx.lineTo(3, 11);
            cx.quadraticCurveTo(3, 6, 8, 6);
            cx.lineTo(14, 6);
            cx.stroke();
          }} />
          <Txt size="small" tone="4" hoverTone="1" lines={1} shrink>{names()}</Txt>
        </View>
      )}
    </If>
  );
}

function SaidTools(props: { itemId: string; ended: { at: number; open: boolean } }) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const value = () => scope.item(props.itemId);
  const text = () => value()?.text ?? "";
  const reply = () => host?.quote?.({ itemId: props.itemId, title: selectionTitle(text()), value: text(), format: "text" });
  const toggle = () => {
    const turn = value()?.turnId;
    if (turn) toggleExpanded(scope.threadId(), turnKey(turn));
  };
  const steps = () => (props.ended.open ? t("workstream.lead.hideSteps") : t("workstream.lead.showSteps"));
  return (
    <ControlRow height={24} place="end">
      <Txt size="small" tone="4" tabular>{clock(props.ended.at)}</Txt>
      <If when={!isNarrow()} else={
        <Menu label={t("thread.more")} align="end" trigger={<MenuIconTrigger icon="more" testID={scopedTestId(scope, "said-more")} />}>
          <If when={host?.quote}><MenuItem icon="reply" label={t("workstream.lead.reply")} testID={scopedTestId(scope, "said-reply")} onSelect={reply} /></If>
          <MenuItem icon="copy" label={t("thread.copy")} testID={scopedTestId(scope, "said-copy")} onSelect={() => copyText(text(), "message")} />
          <MenuItem icon="history" label={steps()} testID={scopedTestId(scope, "said-steps")} onSelect={toggle} />
        </Menu>
      }>
        <If when={host?.quote}><IconButton icon="reply" label={t("workstream.lead.reply")} testID={scopedTestId(scope, "said-reply")} onPress={reply} /></If>
        <CopyIconButton label={t("thread.copy")} text={text} testID={scopedTestId(scope, "said-copy")} />
        <IconButton icon="history" label={steps()} selected={props.ended.open} testID={scopedTestId(scope, "said-steps")} onPress={toggle} />
      </If>
    </ControlRow>
  );
}

export function Said(props: { itemId: string; from: string[]; ended?: { at: number; open: boolean }; bound: () => boolean }) {
  const scope = ThreadScopeContext();
  return (
    <View class="group w-full" testID={scopedTestId(scope, `said-${props.itemId}`)}>
      <View class="h-7 flex-row items-center gap-3">
        <View class="min-w-0 flex-1 flex-row"><Cause from={props.from} /></View>
        <If when={props.ended}>
          {(ended) => (
            <View class="shrink-0" classList={{ "opacity-0 group-hover:opacity-100 focus-within:opacity-100": !ended().open && !isNarrow() }}>
              <SaidTools itemId={props.itemId} ended={ended()} />
            </View>
          )}
        </If>
      </View>
      <AgentText itemId={props.itemId} bound={props.bound} />
    </View>
  );
}

function SentHint(props: { chat: ThreadView; line: ChatLine; since?: number }) {
  const now = signal(Date.now());
  pending().every(1000, () => now.set(Date.now()));
  return (
    <View testID="sent-hint" class="min-w-0 gap-1 py-0.5">
      <Txt size="ui" weight="medium" lines={2}>{threadTitle(props.chat)}</Txt>
      <Txt size="small" tone={props.line.tone} lines={3}>{props.line.text}</Txt>
      <View class="flex-row items-center gap-1.5 pt-1">
        <AgentLogo kind={agentKind(props.chat.agentId, props.chat.envId)} cloud={props.chat.cloud} mono="3" size={14} />
        <Txt grow size="small" tone="3" lines={1}>{threadModelLabel(props.chat)}</Txt>
        <If when={props.since}>{(since) => <Txt size="small" tone="4" tabular>{formatElapsed(now() - since())}</Txt>}</If>
      </View>
    </View>
  );
}

function SentRow(props: { project: ThreadView; sent: SentChat; member?: CrewMember; chat: ThreadView }) {
  const hint = signal(false);
  const line = (): ChatLine => (props.sent.latest && props.member ? chatLine(props.member) : outcomeLine(props.sent.outcome));
  const waiting = () => line().tone === "warning";
  const pr = () => (props.sent.latest ? openPullRequestOf(props.chat) ?? props.chat.pullRequests[0] : undefined);
  const text = () => (isNarrow() && !line().pressing ? "" : line().text);
  const titleRoom = () => (isNarrow() ? TITLE_NARROW : TITLE);
  const row = () => (
    <View role="button" focusable testID={`sent-${props.chat.threadId}`} accessibilityLabel={joinParts([threadTitle(props.chat), line().text].filter(Boolean))}
      class={`group min-w-0 max-w-full flex-row items-center gap-2 self-start pl-1.5 pr-2.5 ${corner.row} ${rowHover} ${focusRing}`} style={{ height: ROW }}
      onPress={() => openChat(props.project, props.chat.threadId, props.chat.envId)}>
      <Icon name="chat" size={14} tone={waiting() ? "warning" : "3"} />
      <View class="min-w-0" classList={{ "shrink-0": !!text(), shrink: !text() }} style={{ maxWidth: text() ? titleRoom() : undefined }}><Txt size="step" tone="1" lines={1}>{threadTitle(props.chat)}</Txt></View>
      <If when={text()}>{(value) => <Txt size="step" tone={line().tone} lines={1} shrink>{value()}</Txt>}</If>
      <If when={props.sent.latest && line().live}><WorkingDots /></If>
      <If when={pr()}>{(link) => <Txt size="step" tone="4" tabular>{t("pr.number", { number: link().number })}</Txt>}</If>
    </View>
  );
  return (
    <If when={!isNarrow()} else={row()}>
      <HoverCard dense size="large" placement="bottom" open={hint()} onOpenChange={(open) => hint.set(open)} trigger={row()}
        content={() => <SentHint chat={props.chat} line={line()} since={line().live ? props.member?.thread.latestUserMessageAt ?? props.chat.createdAt : undefined} />} />
    </If>
  );
}

function Elbows(props: { count: number }) {
  return (
    <Canvas class="absolute left-0 top-0" style={{ width: ELBOW, height: props.count * ROW }} draw={(cx) => {
      cx.strokeStyle = token("line-2");
      cx.lineWidth = 1.5;
      for (let index = 0; index < props.count; index++) {
        const middle = index * ROW + ROW / 2;
        cx.beginPath();
        cx.moveTo(6, index === 0 ? 0 : middle - ROW);
        cx.lineTo(6, middle - 6);
        cx.quadraticCurveTo(6, middle, 12, middle);
        cx.lineTo(ELBOW - 1, middle);
        cx.stroke();
      }
    }} />
  );
}

export function SentChats(props: { chats: SentChat[] }) {
  const scope = ThreadScopeContext();
  const members = computed(() => {
    const project = scope.thread();
    return new Map(project ? membersOf(project).map((member) => [threadKey(member.thread), member]) : []);
  });
  const shown = computed(() => props.chats.flatMap((sent) => {
    const chat = threadOf(sent.threadId, sent.envId ?? scope.thread()?.envId);
    return chat ? [{ sent, chat, member: members().get(threadKey(chat)) }] : [];
  }));
  return (
    <If when={shown().length > 0 ? scope.thread() : undefined}>
      {(project) => (
        <View class="relative w-full" style={{ paddingLeft: ELBOW }} testID={scopedTestId(scope, "sent-chats")}>
          <Elbows count={shown().length} />
          <Each of={shown()} key={({ sent }) => sent.threadId}>
            {(entry) => <SentRow project={project()} sent={entry().sent} member={entry().member} chat={entry().chat} />}
          </Each>
        </View>
      )}
    </If>
  );
}

export function StepsOnDemand(props: { turnId: string }) {
  const scope = ThreadScopeContext();
  const failed = signal<string | null>(null);
  const none = signal(false);
  const load = task(async () => {
    const [envId, threadId] = [scope.envId(), scope.threadId()];
    if (!envId || !threadId) return;
    failed.set(null);
    const result = await loadTurn({ envId, threadId }, props.turnId).catch((): ActionResult => ({ ok: false }));
    if (result.ok) none.set(true);
    else failed.set(failureText(result.code, result.detail));
  });
  watch(() => props.turnId, () => void load());
  return (
    <If when={failed()} else={
      <StepLine testID={scopedTestId(scope, "steps-loading")} active={!none()}
        text={{ verb: none() ? t("workstream.lead.noSteps") : t("workstream.lead.loadingSteps"), live: !none(), expandable: false }} />
    }>
      {(reason) => <StatusLine status={errorStatus(reason())} multiline />}
    </If>
  );
}
