import { context, Scroll, signal, untracked, View, type Accessor, type JSX, type ScrollEvent, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { keptScroll } from "../../lib/scroll";
import { failureText } from "../../shared/failures";
import { agentKind } from "../../shared/models";
import { threadTitle } from "../../shared/names";
import { workbenchIsMaximized } from "../../shared/panes";
import { leaveProjectPage, projectChat, projectPage, projectTab, projectTops, showProjectChat } from "../../shared/projectPanel";
import { threadKey, threadOf } from "../../store/session";
import type { ActionResult, FailureCode, ThreadRef, ThreadView } from "../../store/types";
import { AgentLogo, GitHubLogo } from "../../ui/AgentLogo";
import { corner } from "../../ui/control";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { FloatingIconButton, IconButton, MicroButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { isNarrow } from "../../ui/layout";
import { Turned } from "../../ui/motion";
import { PanelNote } from "../../ui/PanelBar";
import { PickBadge } from "../../ui/PickIcon";
import { Pressable } from "../../ui/Pressable";
import { scrollbarTheme } from "../../ui/scrollbar";
import { errorStatus, StatusLine } from "../../ui/Status";
import { classes, fieldFocus, sayFrame, searchFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
import { EdgeFade } from "../thread/EdgeFade";

export function Face(props: { project: ThreadView; threadId: string }) {
  const chat = () => props.threadId === props.project.threadId ? undefined : threadOf(props.threadId, props.project.envId);
  return (
    <If when={chat()} else={<PickBadge look={props.project.workstream ?? {}} size={32} />}>
      {(thread) => (
        <View class="size-8 shrink-0">
          <Pressable shape="context" label={t("feed.openChat")} testID={`feed-face-${thread().threadId}`} onPress={() => showProjectChat(props.project, thread())}>
            <View class={`size-8 items-center justify-center bg-surface-2 ${corner.round}`}>
              <AgentLogo kind={agentKind(thread().agentId, thread().envId)} cloud={thread().cloud} size={18} mono="1" />
            </View>
          </Pressable>
        </View>
      )}
    </If>
  );
}

export function OutsideFace(props: { label: string; testID: string; onPress: () => void }) {
  return (
    <View class="size-8 shrink-0">
      <Pressable shape="context" label={props.label} testID={props.testID} onPress={props.onPress}>
        <View class={`size-8 items-center justify-center border border-line-1 bg-raised ${corner.round}`}><GitHubLogo size={18} tone="1" /></View>
      </Pressable>
    </View>
  );
}

export const PaneInset = context<Accessor<number>>(() => 0);

export const chatsBeside = () => workbenchIsMaximized() && !isNarrow();

function backFrom(project: ThreadRef): { label: string; testID: string; go: () => void } | undefined {
  if (projectPage(project)) return { label: t("chrome.back"), testID: "project-page-back", go: () => leaveProjectPage(project) };
  if (projectTab(project) !== "chats" || !projectChat(threadKey(project)) || chatsBeside()) return undefined;
  return { label: t("workstream.allChats"), testID: "project-chat-back", go: () => showProjectChat(project, null) };
}

export function BackButton(props: { project: ThreadRef; floating?: boolean }) {
  const Shown = props.floating ? FloatingIconButton : IconButton;
  return (
    <If when={backFrom(props.project)}>
      {(back) => <Shown icon="chevron-left" label={back().label} tip testID={back().testID} onPress={() => back().go()} />}
    </If>
  );
}

export function PaneBar(props: { children: JSX.Element; actions?: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class="shrink-0 flex-row items-center border-b border-line-1 pl-1.5 pr-2" classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}>
      <View class="h-full min-w-0 flex-1 flex-row items-center">{props.children}</View>
      <If when={props.actions}><ControlRow height={28}>{props.actions}</ControlRow></If>
    </View>
  );
}

export function PageBar(props: { project: ThreadRef; title: string; editor?: JSX.Element; actions?: JSX.Element }) {
  const inset = PaneInset();
  return (
    <PaneBar actions={props.actions}>
      <View class="min-w-0 flex-1" classList={{ "pl-2.5": inset() > 0 }}>
        <ControlRow height={28} fit="grow">
          <If when={inset() === 0}><BackButton project={props.project} /></If>
          <If when={props.editor} else={<Txt weight="semibold" lines={1} shrink testID="project-page-title">{props.title}</Txt>}>{(editor) => editor()}</If>
        </ControlRow>
      </View>
    </PaneBar>
  );
}

export function PaneScroll(props: {
  project: ThreadRef;
  head?: JSX.Element;
  over?: JSX.Element;
  class?: string;
  place?: string;
  scrollRef?: (view: ScrollRef) => void;
  onScroll?: (event: ScrollEvent) => void;
  testID?: string;
  children: JSX.Element;
}) {
  const inset = PaneInset();
  const kept = untracked(() => props.place) ? keptScroll(() => props.place ?? "") : undefined;
  const away = signal((kept?.contentOffset?.y ?? 0) > 1);
  let view: ScrollRef | undefined;
  let tops = projectTops(props.project);
  watch(() => projectTops(props.project), (next) => {
    if (next !== tops) view?.scrollTo({ y: 0, animated: true });
    tops = next;
  });
  return (
    <View class="relative min-h-0 flex-1" testID={props.testID}>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="min-h-full w-full" {...kept}
        ref={(target) => { view = target; props.scrollRef?.(target); }}
        onScroll={(event) => {
          away.set(event.offset.y > 1);
          kept?.onScroll(event);
          props.onScroll?.(event);
        }}>
        <View class="shrink-0" style={{ height: inset() }} />
        {props.head}
        <View class={classes("w-full max-w-155 flex-1 self-center", props.class)}>{props.children}</View>
      </Scroll>
      <EdgeFade edge="top" tall={inset() > 0} visible={away()} testID="pane-fade" />
      {props.over}
    </View>
  );
}

export function Filtered<V extends string>(props: { value: V; order: readonly V[]; class?: string; children: (value: V) => JSX.Element }) {
  let last = untracked(() => props.value);
  const from = (next: V) => {
    const step = props.order.indexOf(next) - props.order.indexOf(last);
    last = next;
    return step || undefined;
  };
  return <Each of={[props.value]} key={(value) => value}>{(value) => <Turned from={from(untracked(value))} class={props.class}>{props.children(untracked(value))}</Turned>}</Each>;
}

export function Empty(props: { title: string; text: string; testID: string; children?: JSX.Element }) {
  return (
    <View class="min-h-80 flex-1 items-center justify-center gap-1 px-10" testID={props.testID}>
      <Txt weight="medium">{props.title}</Txt>
      <View class="max-w-70 items-center"><Txt tone="3">{props.text}</Txt></View>
      {props.children}
    </View>
  );
}

export function Waiting(props: { loaded: boolean; error?: FailureCode | null; skeleton?: () => JSX.Element; children: JSX.Element }) {
  const skeleton = () => props.skeleton?.() ?? <View class="p-2"><SkeletonRows look="list" label={t("workstream.loading")} testID="workstream-loading" /></View>;
  return (
    <If when={props.loaded} else={
      <If when={props.error} else={skeleton()}>
        {(code) => <PanelNote text={failureText(code())} testID="workstream-load-error" />}
      </If>
    }>
      {props.children}
    </If>
  );
}

export function Search(props: { value: string; placeholder: string; testID: string; onChange: (value: string) => void; onClose: () => void }) {
  return (
    <View class={`min-w-0 flex-1 flex-row items-center ${searchFrame} ${fieldFocus}`}>
      <Icon name="search" size={14} tone="3" />
      <Input value={props.value} onChange={props.onChange} placeholder={props.placeholder} variant="line" small autoFocus testID={props.testID} />
      <MicroButton icon="close" label={t("forge.clearSearch")} testID={`${props.testID}-close`} onPress={props.onClose} />
    </View>
  );
}

export function SayBox(props: { placeholder: string; label: string; testID: string; disabled?: boolean; onSend: (text: string) => Promise<ActionResult> }) {
  const text = signal("");
  const refused = signal<string | null>(null);
  const ready = () => text().trim().length > 0 && props.disabled !== true;
  const send = task(async () => {
    const value = text().trim();
    if (!value || props.disabled) return;
    refused.set(null);
    text.set("");
    const result = await props.onSend(value).catch((): ActionResult => ({ ok: false }));
    if (result.ok) return;
    refused.set(failureText(result.code, result.detail));
    if (!text()) text.set(value);
  });
  return (
    <View class="gap-1">
      <View class={`${sayFrame} ${fieldFocus}`}>
        <View class="min-w-0 flex-1 flex-row py-1">
          <Input value={text()} onChange={(value) => text.set(value)} placeholder={props.placeholder} accessibilityLabel={props.label} variant="line" small
            testID={props.testID} onSubmit={() => void send()} />
        </View>
        <IconButton icon="arrow-up" label={t("composer.send")} variant={ready() ? "solid" : "soft"} disabled={!ready()} busy={send.busy()} testID={`${props.testID}-send`} onPress={() => void send()} />
      </View>
      <If when={refused()}>{(reason) => <StatusLine status={errorStatus(reason())} multiline />}</If>
    </View>
  );
}

export const projectOf = (project: ThreadRef): ThreadView | undefined => threadOf(project.threadId, project.envId);
export const chatTitle = (project: ThreadView, threadId: string) => threadTitle(threadOf(threadId, project.envId) ?? project);
