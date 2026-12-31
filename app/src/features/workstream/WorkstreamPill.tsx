import { View } from "nsh";
import { t } from "nsh/i18n";
import { EnvIndicator } from "../../shared/EnvIndicator";
import { threadTitle } from "../../shared/names";
import { activeWorkbenchPane } from "../../shared/panes";
import { isRenaming } from "../../shared/rename";
import { LOCAL, threadKey } from "../../store/session";
import type { ThreadView } from "../../store/types";
import { corner } from "../../ui/control";
import { InlineInput } from "../../ui/InlineInput";
import { isNarrow } from "../../ui/layout";
import { ContextMenu } from "../../ui/Menu";
import { PickBadge } from "../../ui/PickIcon";
import { focusRing, pressScale, titlePill } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { shortcuts } from "../../shared/shortcuts";
import { finishThreadRename } from "../sidebar/actions";
import { threadFailure } from "../sidebar/view";
import { toggleWorkstreamPanel } from "./actions";
import { news } from "./feedState";
import { WorkstreamMenu } from "./WorkstreamMenu";

export function WorkstreamPill(props: { thread: ThreadView }) {
  const shown = () => activeWorkbenchPane()?.kind === "workstream";
  const editing = () => isRenaming(threadKey(props.thread), "title");
  const pill = () => (
    <View role="button" focusable testID="workstream-pill" accessibilityLabel={threadTitle(props.thread)} accessibilityState={{ expanded: shown() }}
      tooltip={<Tip label={shown() ? t("workstream.hidePanel") : t("workstream.showPanel")} shortcut={shortcuts.workbench} placement="bottom" />}
      class={`group ${titlePill} ${focusRing} ${pressScale}`} onPress={toggleWorkstreamPanel}>
      <PickBadge look={props.thread.workstream ?? {}} size={24} />
      <Txt size="title" weight="semibold" lines={1} shrink testID="thread-title">{threadTitle(props.thread)}</Txt>
      <If when={props.thread.envId !== LOCAL}><EnvIndicator testID="thread-env" envId={props.thread.envId} /></If>
      <If when={!shown() && news(props.thread)}>{(color) => <View testID="workstream-pill-news" class={`size-1.5 shrink-0 ${corner.round} ${color()}`} />}</If>
    </View>
  );
  return (
    <If when={!editing()} else={
      <View class={`${titlePill} w-65`}>
        <PickBadge look={props.thread.workstream ?? {}} size={24} />
        <InlineInput testID="thread-title-input" value={props.thread.title} label={t("more.rename")} onDone={(value) => finishThreadRename(props.thread, value)} />
      </View>
    }>
      <If when={!isNarrow()} else={pill()}>
        <ContextMenu failure={threadFailure(props.thread)} trigger={pill()}>
          <WorkstreamMenu thread={props.thread} renameIn="title" />
        </ContextMenu>
      </If>
    </If>
  );
}
