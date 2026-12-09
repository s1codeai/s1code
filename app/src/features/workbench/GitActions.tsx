import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import type { ThreadView } from "../../store/types";
import { isOnline, rootOf } from "../../store/session";
import { Dialog } from "../../ui/Dialog";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { CommandOutput, CommitDialog, GitProgress, phaseLabels } from "./CommitDialog";
import { DetailRow, SplitRow } from "./DetailsParts";
import { initializeGit, refreshGitState, threadGitInitTarget } from "./git";
import { createGitActions, quickActions, type GitActionsState } from "./gitFlow";
import { PublishRepositoryDialog } from "./PublishRepositoryDialog";

function PushOutputDialog(props: { git: GitActionsState; open: boolean; onOpenChange: (open: boolean) => void }) {
  return (
    <Dialog open={props.open && props.git.output() != null} title={t("git.action.output")} dismissLabel={t("common.close")} size="wide"
      testID="git-push-output-dialog" onOpenChange={props.onOpenChange}
      meta={
        <If when={props.git.output()?.upstreamBranch}>
          {(branch) => <Txt size="small" tone="3" lines={1} shrink>{t("git.action.upstream", { branch: branch() })}</Txt>}
        </If>
      }>
      <If when={props.git.output()}>
        {(output) => (
          <View class="min-w-0 gap-2 rounded-(--radius-row) bg-surface-2 px-2.5 py-2">
            <GitProgress actions={props.git.pushProgress()} />
            <If when={!props.git.pushProgress().some((action) => action.lines.length > 0)}>
              <CommandOutput result={output()} />
            </If>
          </View>
        )}
      </If>
    </Dialog>
  );
}

export function GitActions(props: { thread: ThreadView; changes?: boolean }) {
  const git = createGitActions(() => props.thread);
  const pushOutputOpen = signal(false);
  const publishTarget = signal<{ key: string; thread: ThreadView; envId: string; cwd: string } | null>(null);
  const activePublish = () => {
    const target = publishTarget();
    return target?.key === git.checkoutKey() && isOnline(props.thread.envId) ? target : null;
  };
  watch(() => [git.checkoutKey(), isOnline(props.thread.envId)] as const, () => {
    if (!activePublish()) publishTarget.set(null);
    pushOutputOpen.set(false);
  });
  const openPublish = () => {
    const thread = props.thread;
    const cwd = rootOf(thread);
    if (cwd && !git.busy() && git.info()?.canPublish) publishTarget.set({ key: git.checkoutKey(), thread, envId: thread.envId, cwd });
  };
  const quick = () => quickActions[git.choice()];
  const running = () => git.runningAction();
  const phase = () => git.progress().find((action) => action.running)?.label;
  const title = () => {
    const action = running();
    if (action) return quickActions[action].label();
    return git.success()?.title() ?? (git.loading() ? t("git.action.loading") : quick().label());
  };
  const subtitle = () => {
    const step = phase();
    if (step) return phaseLabels[step]();
    return running() ? t("git.action.busy") : git.success()?.description?.();
  };
  const id = (name: string) => props.changes ? `changes-git-${name}` : `git-${name}`;
  const hint = () => {
    if (running() || git.busy()) return t("git.action.busy");
    if (git.loading()) return t("git.action.loading");
    if (git.info()?.unresolvedConflicts) return t("git.action.error.unresolvedConflicts");
    if (git.info()?.canCommit && !git.info()?.canGenerate) return t("git.action.reviewMessage");
    return quick().hint?.();
  };
  const menuLabel = () => t("git.action.options");
  const menuHint = () => git.busy() || !git.info() ? hint() ?? menuLabel() : menuLabel();
  const initTarget = () => git.choice() === "initialize" ? threadGitInitTarget(props.thread) : undefined;
  const repositoryActions = (
    <If when={git.info()?.repo || (git.checkoutKey() && !git.info())}>
      <View class="min-w-0" classList={{ "w-full": !props.changes }} testID={props.changes ? "changes-git-actions" : "details-git-actions"}>
        <SplitRow
          compact={props.changes}
          icon={git.success() ? "check" : quick().icon}
          label={title()}
          subtitle={subtitle()}
          detail={<If when={running() && git.elapsed() > 0}>
            <Txt size="small" tone="3" tabular>{t("git.action.elapsed", { seconds: git.elapsed() })}</Txt>
          </If>}
          tooltip={hint() ?? title()}
          disabled={git.busy() || !git.canPrimary() || Boolean(git.success())}
          testID={id("action-primary")}
          menuLabel={menuLabel()}
          menuTooltip={menuHint()}
          menuDisabled={git.busy() || !git.info()}
          triggerTestID={id("action-menu")}
          busy={Boolean(running())}
          success={Boolean(git.success())}
          onPress={() => git.choice() === "noRemote" ? openPublish() : void git.primary()}
        >
          <MenuItem testID={id("action-commit-only")} icon="commit" label={t("git.action.commit")} disabled={git.busy() || !git.info()?.canCommit}
            hint={git.info()?.canCommit ? undefined : t("git.menu.cleanTree")}
            onSelect={() => void git.commitOnly()} />
          <MenuItem testID={id("action-push-only")} icon="push" label={t("git.action.push")} disabled={git.busy() || !git.info()?.canPush}
            hint={git.info()?.canPush ? undefined : quick().pushHint()}
            onSelect={() => void git.pushOnly()} />
          <MenuItem testID={id("action-create-pr")} icon="pull-request" label={t("git.action.createPr")}
            disabled={git.busy() || !git.info()?.canCreatePr}
            hint={git.info()?.canCreatePr ? undefined : t("git.menu.prUnavailable")}
            onSelect={() => void git.createPr()} />
          <If when={git.info()?.canPublish}>
            <MenuItem testID={id("action-publish")} icon="push" label={t("repository.publish")}
              disabled={git.busy()} onSelect={openPublish} />
          </If>
          <If when={git.output()}>
            <MenuSeparator />
            <MenuItem testID={id("push-output")} label={t("git.action.output")} onSelect={() => pushOutputOpen.set(true)} />
          </If>
        </SplitRow>
      </View>
      <CommitDialog git={git} />
      <PushOutputDialog git={git} open={pushOutputOpen()} onOpenChange={(next) => pushOutputOpen.set(next)} />
    </If>
  );
  return (
    <>
      <If when={initTarget()}>
        <DetailRow icon={quick().icon} testID={id("action-initialize")}
          label={initializeGit.busy() ? t("git.action.initializing") : quick().label()}
          onPress={initializeGit.busy() ? undefined : () => {
            const current = initTarget();
            if (current) void initializeGit(current);
          }} />
      </If>
      {repositoryActions}
      <PublishRepositoryDialog target={activePublish()} canPublish={() => Boolean(activePublish() && git.info()?.canPublish)}
        onClose={() => publishTarget.set(null)} onChange={(changed) => {
          const target = publishTarget();
          if (target === changed) refreshGitState(target.thread);
        }} />
    </>
  );
}
