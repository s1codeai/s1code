import { Canvas, computed, signal, token, View } from "nsh";
import { t } from "nsh/i18n";
import { formatElapsed, joinParts } from "../../../i18n/format";
import { pending } from "../../../lib/timers";
import { agentKind, threadModelLabel } from "../../../shared/models";
import { threadTitle } from "../../../shared/names";
import { threadKey, threadOf } from "../../../store/session";
import type { ThreadView } from "../../../store/types";
import { AgentLogo } from "../../../ui/AgentLogo";
import { corner } from "../../../ui/control";
import { Icon } from "../../../ui/Icon";
import { isNarrow } from "../../../ui/layout";
import { ContextMenu } from "../../../ui/Menu";
import { focusRing, rowHover } from "../../../ui/styles";
import { HoverCard } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
import { WorkingDots } from "../../../ui/WorkingDots";
import { threadFailure } from "../../sidebar/view";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { membersOf } from "../../workbench/AgentCrew";
import type { CrewMember } from "../../workbench/crew";
import { asksInChat } from "../asks";
import { chatLine, outcomeLine, type ChatLine } from "../chatLine";
import { ChatMenu } from "../ChatMenu";
import { openPullRequestOf } from "../groups";
import type { MessageTools, SentChat } from "./rows";
import { openChat, Tools, toolsHover, toolsRoom } from "./Said";

const ROW = 30;
const ELBOW = 18;
const TITLE = 340;
const TITLE_NARROW = 190;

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
  let pointed = false;
  const line = (): ChatLine => (props.sent.latest && props.member ? chatLine(props.member, asksInChat(props.project)) : outcomeLine(props.sent.outcome));
  const waiting = () => line().tone === "warning";
  const pr = () => (props.sent.latest ? openPullRequestOf(props.chat) ?? props.chat.pullRequests[0] : undefined);
  const text = () => (isNarrow() && !line().pressing ? "" : line().text);
  const titleRoom = () => (isNarrow() ? TITLE_NARROW : TITLE);
  const row = () => (
    <View role="button" focusable testID={`sent-${props.chat.threadId}`} accessibilityLabel={joinParts([threadTitle(props.chat), line().text].filter(Boolean))}
      class={`group min-w-0 max-w-full flex-row items-center gap-2 self-start pl-1.5 pr-2.5 ${corner.row} ${rowHover} ${focusRing}`} style={{ height: ROW }}
      onMouseMove={() => { pointed = true; }} onMouseLeave={() => { pointed = false; }}
      onPress={() => openChat(props.project, props.chat.threadId, props.chat.envId)}>
      <Icon name="chat" size={14} tone={waiting() ? "warning" : "3"} />
      <View class="min-w-0" classList={{ "shrink-0": !!text(), shrink: !text() }} style={{ maxWidth: text() ? titleRoom() : undefined }}><Txt size="step" tone="1" lines={1}>{threadTitle(props.chat)}</Txt></View>
      <If when={text()}>{(value) => <Txt size="step" tone={line().tone} lines={1} shrink>{value()}</Txt>}</If>
      <If when={props.sent.latest && line().live}><WorkingDots /></If>
      <If when={pr()}>{(link) => <Txt size="step" tone="4" tabular>{t("pr.number", { number: link().number })}</Txt>}</If>
    </View>
  );
  const hinted = () => (
    <If when={!isNarrow()} else={row()}>
      <HoverCard dense size="large" placement="bottom" open={hint()} onOpenChange={(open) => hint.set(open && pointed)} trigger={row()}
        content={() => <SentHint chat={props.chat} line={line()} since={line().live ? props.member?.thread.latestUserMessageAt ?? props.chat.createdAt : undefined} />} />
    </If>
  );
  return <ContextMenu failure={threadFailure(props.chat)} trigger={hinted()}><ChatMenu project={props.project} thread={props.chat} /></ContextMenu>;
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

export function SentChats(props: { chats: SentChat[]; tools?: MessageTools }) {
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
    <View class="relative w-full" {...toolsHover(() => props.tools?.itemId)}>
      <If when={shown().length > 0 ? scope.thread() : undefined}>
        {(project) => (
          <View class="relative w-full" style={{ paddingLeft: ELBOW }} testID={scopedTestId(scope, "sent-chats")}>
            <Elbows count={shown().length} />
            <Each of={shown()} key={({ sent }) => sent.threadId}>
              {(entry, index) => (
                <View class="w-full" style={{ paddingRight: props.tools && index() === 0 ? toolsRoom() : 0 }}>
                  <SentRow project={project()} sent={entry().sent} member={entry().member} chat={entry().chat} />
                </View>
              )}
            </Each>
          </View>
        )}
      </If>
      <If when={props.tools}>
        {(tools) => <View class="absolute right-0 top-0 justify-center" style={{ height: ROW }}><Tools itemId={tools().itemId} steps={tools().steps} /></View>}
      </If>
    </View>
  );
}
