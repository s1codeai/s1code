import { untracked, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { copyText, reportAsync } from "../../shared/feedback";
import { openSideChat } from "../../shared/panes";
import { openThread } from "../../store/selection";
import { isOnline, stopsAlone } from "../../store/session";
import { cancelRun } from "../../store/threads";
import type { ThreadView } from "../../store/types";
import { ContextMenu, MenuItem } from "../../ui/Menu";

type SubagentProps = { thread: ThreadView; result?: () => string };

export function SubagentItems(props: SubagentProps) {
  const { stops, result } = untracked(() => {
    const text = props.result?.() || props.thread.delegationResult?.preview?.trim() || "";
    return { stops: props.thread.busy && stopsAlone(props.thread) && isOnline(props.thread.envId), result: props.thread.busy ? "" : text };
  });
  return (
    <>
      <MenuItem icon="workbench" label={t("browser.openPanel")} testID="subagent-open-panel" onSelect={() => openSideChat(props.thread.threadId, props.thread.envId)} />
      <MenuItem icon="maximize" label={t("workbench.openInMain")} testID="subagent-open-main" onSelect={() => openThread(props.thread.threadId, props.thread.envId)} />
      <If when={stops}>
        <MenuItem icon="stop" label={t("composer.stop")} testID="subagent-stop" disabled={!props.thread.busy}
          onSelect={() => void reportAsync(cancelRun(props.thread.envId, props.thread.threadId))} />
      </If>
      <If when={result}>
        {(text) => <MenuItem icon="copy" label={t("menu.copyResult")} testID="subagent-copy" onSelect={() => copyText(text(), "text")} />}
      </If>
    </>
  );
}

export function SubagentMenu(props: SubagentProps & { class?: string; trigger: JSX.Element }) {
  return <ContextMenu class={props.class} trigger={props.trigger}><SubagentItems thread={props.thread} result={props.result} /></ContextMenu>;
}
