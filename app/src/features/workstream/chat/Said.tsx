import { Canvas, signal, token, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinList } from "../../../i18n/format";
import { CopyIconButton } from "../../../shared/CopyButton";
import { copyText } from "../../../shared/feedback";
import { threadTitle } from "../../../shared/names";
import { openSideChat } from "../../../shared/panes";
import { threadOf } from "../../../store/session";
import type { ThreadView } from "../../../store/types";
import { corner } from "../../../ui/control";
import { ControlRow } from "../../../ui/ControlRow";
import { IconButton } from "../../../ui/IconButton";
import { isNarrow } from "../../../ui/layout";
import { Menu, MenuHeader, MenuIconTrigger, MenuItem } from "../../../ui/Menu";
import { ResultContext } from "../../../ui/Result";
import { focusRing } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { AgentText } from "../../thread/AgentText";
import { toggleExpanded } from "../../thread/expanded";
import { turnKey } from "../../thread/rows";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { selectionTitle } from "../../thread/ThreadResults";
import type { MessageTools, Steps } from "./rows";
import { clock } from "./TimeMark";

export function openChat(project: ThreadView | undefined, threadId: string, envId?: string) {
  if (project) openSideChat(threadId, envId ?? project.envId, project.threadId, project.envId);
}

const hovered = signal<string | null>(null);

export const toolsHover = (itemId: () => string | undefined) => ({
  onMouseEnter: () => hovered.set(itemId() ?? null),
  onMouseLeave: () => hovered.update((current) => (current === itemId() ? null : current)),
});

export function Tools(props: MessageTools) {
  const scope = ThreadScopeContext();
  const host = ResultContext();
  const value = () => scope.item(props.itemId);
  const text = () => value()?.text ?? "";
  const time = () => clock(value()?.createdAt ?? 0);
  const reply = () => host?.quote?.({ itemId: props.itemId, title: selectionTitle(text()), value: text(), format: "text" });
  const label = (steps: Steps) => (steps.open ? t("workstream.lead.hideSteps") : t("workstream.lead.showSteps"));
  const toggle = (steps: Steps) => toggleExpanded(scope.threadId(), turnKey(steps.turnId));
  const shown = () => isNarrow() || props.steps?.open === true || hovered() === props.itemId;
  return (
    <If when={value() && value()?.status !== "running"}>
      <View class="focus-within:opacity-100" classList={{ "opacity-0": !shown(), "opacity-60": isNarrow() }} testID={scopedTestId(scope, `tools-${props.itemId}`)}>
        <ControlRow height={24} place="end">
          <If when={!isNarrow()} else={
            <Menu label={t("thread.more")} align="end" trigger={<MenuIconTrigger icon="more" testID={scopedTestId(scope, "said-more")} />}>
              <MenuHeader label={time()} />
              <If when={host?.quote}><MenuItem icon="reply" label={t("workstream.lead.reply")} testID={scopedTestId(scope, "said-reply")} onSelect={reply} /></If>
              <MenuItem icon="copy" label={t("thread.copy")} testID={scopedTestId(scope, "said-copy")} onSelect={() => copyText(text(), "message")} />
              <If when={props.steps}>
                {(steps) => <MenuItem icon="history" label={label(steps())} testID={scopedTestId(scope, "said-steps")} onSelect={() => toggle(steps())} />}
              </If>
            </Menu>
          }>
            <Txt size="small" tone="4" tabular>{time()}</Txt>
            <If when={host?.quote}><IconButton icon="reply" label={t("workstream.lead.reply")} testID={scopedTestId(scope, "said-reply")} onPress={reply} /></If>
            <CopyIconButton label={t("thread.copy")} text={text} testID={scopedTestId(scope, "said-copy")} />
            <If when={props.steps}>
              {(steps) => <IconButton icon="history" label={label(steps())} selected={steps().open} testID={scopedTestId(scope, "said-steps")} onPress={() => toggle(steps())} />}
            </If>
          </If>
        </ControlRow>
      </View>
    </If>
  );
}

export const toolsRoom = () => (isNarrow() ? 28 : 144);

export function ToolsBeside(props: { tools?: MessageTools; children: JSX.Element | null }) {
  return (
    <View class="relative w-full" style={{ paddingRight: props.tools ? toolsRoom() : 0 }} {...toolsHover(() => props.tools?.itemId)}>
      {props.children}
      <If when={props.tools}>{(tools) => <View class="absolute right-0 top-px"><Tools itemId={tools().itemId} steps={tools().steps} /></View>}</If>
    </View>
  );
}

function Cause(props: { from: string[] }) {
  const scope = ThreadScopeContext();
  const project = () => scope.thread();
  const chats = () => props.from.flatMap((id) => threadOf(id, project()?.envId) ?? []);
  const names = () => joinList(chats().map(threadTitle));
  return (
    <If when={chats()[0]}>
      {(first) => (
        <View class="flex-row pb-1">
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
        </View>
      )}
    </If>
  );
}

export function Said(props: { itemId: string; from: string[]; steps?: Steps; toolsBelow: boolean; bound: () => boolean }) {
  const scope = ThreadScopeContext();
  return (
    <View class="relative -mb-5 w-full pb-5" testID={scopedTestId(scope, `said-${props.itemId}`)} {...toolsHover(() => props.itemId)}>
      <Cause from={props.from} />
      <AgentText itemId={props.itemId} bound={props.bound} />
      <If when={!props.toolsBelow}>
        <View class="absolute bottom-0 right-0"><Tools itemId={props.itemId} steps={props.steps} /></View>
      </If>
    </View>
  );
}
