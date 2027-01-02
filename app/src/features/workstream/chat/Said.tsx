import { computed, View } from "nsh";
import { t } from "nsh/i18n";
import { CopyIconButton } from "../../../shared/CopyButton";
import { copyText } from "../../../shared/feedback";
import { threadTitle } from "../../../shared/names";
import { openSideChat } from "../../../shared/panes";
import { threadOf } from "../../../store/session";
import type { ThreadView } from "../../../store/types";
import { IconButton } from "../../../ui/IconButton";
import { MentionTags } from "../../../ui/Mention";
import { ContextMenu, MenuHeader, MenuItem } from "../../../ui/Menu";
import { ResultContext, SelectionArea } from "../../../ui/Result";
import { messageRoom, projectBubble } from "../../../ui/styles";
import { AgentText } from "../../thread/AgentText";
import { toggleExpanded } from "../../thread/expanded";
import { selectionTitle } from "../../thread/quote";
import { turnKey } from "../../thread/rows";
import { scopedTestId, ThreadScopeContext } from "../../thread/scope";
import { projectOfThread } from "../openItem";
import { TaskMenuItem } from "../TaskMenuItem";
import { Beside, besideRoom, touch } from "./Beside";
import { spokenText } from "./news";
import type { Steps } from "./rows";
import { chatLink, withSources } from "./sources";
import { dateAndTime } from "./TimeMark";

export function openChat(project: ThreadView | undefined, threadId: string, envId?: string) {
  if (project) openSideChat(threadId, envId ?? project.envId, project.threadId, project.envId);
}

export function replyTo(itemId: () => string, text: () => string) {
  const host = ResultContext();
  return (selected: () => string = () => "") => {
    const quote = host?.quote;
    return quote && (() => {
      const value = selected() || text();
      quote({ itemId: itemId(), title: selectionTitle(value), value, format: "text" });
    });
  };
}

const stepsLabel = (steps: Steps) => (steps.open ? t("workstream.lead.hideSteps") : t("workstream.lead.showSteps"));

export function Said(props: { itemId: string; from: string[]; steps?: Steps; bound: () => boolean }) {
  const scope = ThreadScopeContext();
  const value = () => scope.item(props.itemId);
  const text = () => spokenText(value());
  const id = (name: string) => scopedTestId(scope, `said-${name}`);
  const reply = replyTo(() => props.itemId, text);
  const toggle = (steps: Steps) => toggleExpanded(scope.threadId(), turnKey(steps.turnId));
  const sources = computed(() => props.from.flatMap((threadId) => {
    const chat = threadOf(threadId, scope.envId() ?? undefined);
    return chat ? [chatLink(chat, threadTitle(chat))] : [];
  }));
  const box = () => (
    <View class={projectBubble.agent} testID={scopedTestId(scope, `box-${props.itemId}`)} focusable={false} onPress={touch(props.itemId)}>
      <MentionTags.Provider value>
        <AgentText itemId={props.itemId} bound={props.bound} finish={(words) => withSources(value()?.taskNews.length ? text() : words, sources())} />
      </MentionTags.Provider>
      <If when={value() && value()?.status !== "running"}>
        <Beside side="end" itemId={props.itemId} held={props.steps?.open} testID={scopedTestId(scope, `tools-${props.itemId}`)}>
          <If when={reply()}>{(run) => <IconButton icon="reply" label={t("workstream.lead.reply")} tip={{ placement: "top" }} testID={id("reply")} onPress={() => run()()} />}</If>
          <CopyIconButton label={t("thread.copy")} tip={{ placement: "top" }} text={text} testID={id("copy")} />
          <If when={props.steps}>
            {(steps) => <IconButton icon="history" label={stepsLabel(steps())} tip={{ placement: "top" }} selected={steps().open} testID={id("steps")} onPress={() => toggle(steps())} />}
          </If>
        </Beside>
      </If>
    </View>
  );
  return (
    <View class="group w-full flex-row" style={{ paddingRight: besideRoom }} testID={id(props.itemId)}>
      <View class={`${messageRoom} items-start`}>
        <SelectionArea class="items-start">
          {(selected) => (
            <ContextMenu area trigger={box()}>
              <MenuHeader label={dateAndTime(value()?.createdAt ?? 0)} />
              <If when={reply(selected)}>{(run) => <MenuItem icon="reply" label={t("workstream.lead.reply")} testID={id("menu-reply")} onSelect={() => run()()} />}</If>
              <MenuItem icon="copy" label={t("thread.copy")} testID={id("menu-copy")} onSelect={() => copyText(selected() || text(), "message")} />
              <TaskMenuItem project={projectOfThread(scope.threadId(), scope.envId() ?? "")} text={() => selected() || text()} testID={id("menu-task")} />
              <If when={props.steps}>{(steps) => <MenuItem icon="history" label={stepsLabel(steps())} testID={id("menu-steps")} onSelect={() => toggle(steps())} />}</If>
            </ContextMenu>
          )}
        </SelectionArea>
      </View>
    </View>
  );
}
