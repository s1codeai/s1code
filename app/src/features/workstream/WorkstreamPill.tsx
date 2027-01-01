import { View } from "nsh";
import { t } from "nsh/i18n";
import { threadTitle } from "../../shared/names";
import { activeWorkbenchPane } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { Icon } from "../../ui/Icon";
import { InlineInput } from "../../ui/InlineInput";
import { ContextMenu } from "../../ui/Menu";
import { PickBadge } from "../../ui/PickIcon";
import { focusRing, projectPill as pill, pressScale, titlePill } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { shortcuts } from "../../shared/shortcuts";
import { finishThreadRename } from "../sidebar/actions";
import { threadFailure } from "../sidebar/view";
import { toggleWorkstreamPanel } from "./actions";
import { WorkstreamMenu } from "./WorkstreamMenu";

export function WorkstreamPill(props: { thread: ThreadView }) {
  const shown = () => activeWorkbenchPane()?.kind === "workstream";
  const editing = () => isRenaming(threadKey(props.thread), "title");
  const name = () => (
    <View role="button" focusable testID="workstream-pill" accessibilityLabel={threadTitle(props.thread)} accessibilityState={{ expanded: shown() }}
      tooltip={<Tip label={shown() ? t("workstream.hidePanel") : t("workstream.showPanel")} shortcut={shortcuts.workbench} placement="bottom" />}
      class={`group relative ${pill.row} ${focusRing} ${pressScale}`} onPress={toggleWorkstreamPanel}>
      <View class={pill.ground} />
      <PickBadge look={props.thread.workstream ?? {}} size={24} />
      <Txt size="title" weight="semibold" lines={1} shrink testID="thread-title">{threadTitle(props.thread)}</Txt>
      <View class={pill.arrow} testID="workstream-pill-arrow"><Icon name={shown() ? "chevron-left" : "chevron-right"} size={14} tone="3" /></View>
    </View>
  );
  return (
    <If when={!editing()} else={
      <View class={`${titlePill} w-65`}>
        <PickBadge look={props.thread.workstream ?? {}} size={24} />
        <InlineInput testID="thread-title-input" value={props.thread.title} label={t("more.rename")} onDone={(value) => finishThreadRename(props.thread, value)} />
      </View>
    }>
      <ContextMenu failure={threadFailure(props.thread)} trigger={name()}>
        <WorkstreamMenu thread={props.thread} renameIn="title" />
      </ContextMenu>
    </If>
  );
}
