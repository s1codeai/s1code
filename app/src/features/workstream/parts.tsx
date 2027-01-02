import { context, Scroll, signal, untracked, View, type Accessor, type JSX, type ScrollEvent, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../lib/reactive";
import { keptScroll } from "../../lib/scroll";
import { failureText } from "../../shared/failures";
import { threadTitle } from "../../shared/names";
import { projectTops } from "../../shared/projectPanel";
import { threadOf } from "../../store/session";
import type { ActionResult, FailureCode, ThreadRef, ThreadView } from "../../store/types";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton, MicroButton } from "../../ui/IconButton";
import { Input } from "../../ui/Input";
import { isNarrow } from "../../ui/layout";
import { PageShown } from "../../ui/KeptPages";
import { PanelNote } from "../../ui/PanelBar";
import { scrollbarTheme } from "../../ui/scrollbar";
import { errorStatus, StatusLine } from "../../ui/Status";
import { classes, fieldFocus, sayFrame, searchFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { SkeletonRows } from "../../ui/Skeleton";
import { EdgeFade } from "../thread/EdgeFade";

export const PaneInset = context<Accessor<number>>(() => 0);

export function PaneBar(props: { children: JSX.Element; actions?: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class="shrink-0 flex-row items-center pl-3 pr-3" classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}>
      <View class="h-full min-w-0 flex-1 flex-row items-center">{props.children}</View>
      <If when={props.actions}><ControlRow height={28}>{props.actions}</ControlRow></If>
    </View>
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
  const shown = PageShown();
  const kept = untracked(() => props.place) ? keptScroll(() => props.place ?? "") : undefined;
  const away = signal((kept?.contentOffset?.y ?? 0) > 1);
  let view: ScrollRef | undefined;
  let tops = projectTops(props.project);
  watch(() => projectTops(props.project), (next) => {
    if (next !== tops && shown()) view?.scrollTo({ y: 0, animated: true });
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
