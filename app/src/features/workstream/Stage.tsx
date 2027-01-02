import { keymap, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { threadTitle } from "../../shared/names";
import type { ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { PanelBar } from "../../ui/PanelBar";
import { Txt } from "../../ui/Txt";
import { watch } from "../../lib/reactive";
import { ProjectChatView } from "./ProjectChatView";
import { canLeaveView, closeProjectViewer, leaveView, makerOf, makerShown, showProjectChat, toggleMaker, turnView, viewed, type ProjectView } from "./viewer";

export type Turns = { before?: ProjectView; after?: ProjectView; place?: { current: number; total: number } };

function Turn(props: { turns: Turns }) {
  const go = (view: ProjectView | undefined) => () => { if (view) turnView(view); };
  watch(() => props.turns, ({ before, after }) => keymap.bind({ arrowleft: go(before), arrowright: go(after) }, { when: "notEditing" }));
  return (
    <>
      <IconButton icon="chevron-left" label={t("result.previous")} tip disabled={!props.turns.before} testID="project-viewer-previous" onPress={go(props.turns.before)} />
      <If when={props.turns.place}>{(place) => <Txt size="small" tone="3" tabular testID="project-viewer-place">{t("question.progress", place())}</Txt>}</If>
      <IconButton icon="chevron-right" label={t("result.next")} tip disabled={!props.turns.after} testID="project-viewer-next" onPress={go(props.turns.after)} />
    </>
  );
}

function Maker(props: { project: ThreadView; chat: ThreadView }) {
  const open = () => (isNarrow() ? showProjectChat(props.project, props.chat) : toggleMaker(props.chat));
  return (
    <Button icon="chat" quiet="3" cut label={threadTitle(props.chat)} selected={makerShown() === props.chat.threadId} testID="project-viewer-maker" onPress={open} />
  );
}

export function Stage(props: { project: ThreadView; icon?: JSX.Element; title: string; editor?: JSX.Element; turns?: Turns; actions?: JSX.Element; testID: string; children: JSX.Element }) {
  const maker = () => makerOf(props.project, viewed());
  const beside = () => (isNarrow() || makerShown() !== maker()?.threadId ? undefined : maker());
  return (
    <View class="min-h-0 min-w-0 flex-1" testID={props.testID}>
      <PanelBar height={28}>
        <If when={canLeaveView()}>
          <IconButton icon="arrow-left" label={t("chrome.back")} tip testID="project-viewer-back" onPress={leaveView} />
        </If>
        <View class="min-w-0 flex-1 flex-row items-center gap-2 pl-2">
          {props.icon}
          <If when={props.editor} else={<Txt weight="medium" lines={1} shrink testID="project-viewer-title">{props.title}</Txt>}>{(editor) => editor()}</If>
          <If when={maker()}>{(chat) => <View class="min-w-12 shrink"><Maker project={props.project} chat={chat()} /></View>}</If>
        </View>
        <If when={props.turns}>{(turns) => <Turn turns={turns()} />}</If>
        {props.actions}
        <IconButton icon="close" label={t("common.close")} testID="project-viewer-close" onPress={closeProjectViewer} />
      </PanelBar>
      <View class="min-h-0 min-w-0 flex-1 flex-row">
        <View class="min-h-0 min-w-0 flex-1">{props.children}</View>
        <If when={beside()}>
          {(chat) => <View class="h-full w-100 shrink-0 border-l border-line-1" testID="project-viewer-beside"><ProjectChatView project={props.project} chat={chat()} beside /></View>}
        </If>
      </View>
    </View>
  );
}
