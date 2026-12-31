import { untracked } from "nsh";
import { t } from "nsh/i18n";
import { copyText } from "../../shared/feedback";
import { startNewThreadOnBranch } from "../../store/selection";
import type { ThreadView } from "../../store/types";
import { MenuItem } from "../../ui/Menu";
import { openWorktreeSettings } from "../environments/target";

export function BranchItems(props: { name?: string | null; worktree?: string | null; current?: boolean; thread?: ThreadView; pick?: { asks: boolean; run: () => void } }) {
  const { name, worktree, current, pick, thread } = untracked(() => ({ name: props.name, worktree: props.worktree, current: props.current, pick: props.pick, thread: props.thread }));
  const starts = thread && !thread.archived && name && (current || worktree) ? thread : undefined;
  return (
    <>
      <If when={pick}>
        {(way) => <MenuItem icon="branch" label={t("branchPicker.switch")} asks={way().asks} testID="branch-switch" onSelect={() => way().run()} />}
      </If>
      <If when={starts}>
        {(owner) => <MenuItem icon="new-chat" label={t("new.worktree.newOnBranch")} testID="branch-new-chat"
          onSelect={() => startNewThreadOnBranch(owner(), current ? undefined : { branch: name, path: worktree })} />}
      </If>
      <If when={name}>
        {(branch) => <MenuItem icon="copy" label={t("details.copyBranch")} testID="branch-copy" onSelect={() => copyText(branch(), "branch")} />}
      </If>
      <If when={thread && worktree ? { envId: thread.envId, path: worktree } : undefined}>
        {(place) => <MenuItem icon="worktree" label={t("menu.showWorktree")} testID="branch-show-worktree" onSelect={() => openWorktreeSettings(place().envId, place().path)} />}
      </If>
    </>
  );
}
