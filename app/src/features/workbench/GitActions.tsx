import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import type { ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { Txt } from "../../ui/Txt";
import { CommandOutput, CommitDialog, GitProgress } from "./CommitDialog";
import { DetailRow, SplitRow } from "./DetailsParts";
import { initializeGit, threadGitInitTarget } from "./git";
import { createGitActions, quickActions, type GitActionsState } from "./gitFlow";

function PushOutputDialog(props: { git: GitActionsState; open: boolean; onOpenChange: (open: boolean) => void }) {
  return (
    <Dialog open={props.open && props.git.output() != null} title={t("git.action.output")} closeLabel={t("common.close")}
      testID="git-push-output-dialog" onOpen={() => {}} onOpenChange={props.onOpenChange}
      actions={<Button label={t("common.close")} onPress={() => props.onOpenChange(false)} />}>
      <If when={props.git.output()}>
        {(output) => (
          <>
            <If when={output().upstreamBranch}>
              {(branch) => <Txt>{t("git.action.upstream", { branch: branch() })}</Txt>}
            </If>
            <GitProgress actions={props.git.pushProgress()} />
            <If when={!props.git.pushProgress().some((action) => action.lines.length > 0)}>
              <CommandOutput result={output()} />
            </If>
          </>
        )}
      </If>
    </Dialog>
  );
}

export function GitActions(props: { thread: ThreadView; changes?: boolean }) {
  const git = createGitActions(() => props.thread);
  const pushOutputOpen = signal(false);
  const quick = () => quickActions[git.choice()];
  const id = (name: string) => props.changes ? `changes-git-${name}` : `git-${name}`;
  const hint = () => quick().hint?.();
  const initTarget = () => git.choice() === "initialize" ? threadGitInitTarget(props.thread) : undefined;
  const repositoryActions = (
    <If when={git.info()?.repo}>
      <View class="w-full" testID={props.changes ? "changes-git-actions" : "details-git-actions"}>
        <SplitRow
          icon={quick().icon}
          label={quick().label()}
          accessibilityLabel={hint() ?? quick().label()}
          tooltip={hint()}
          disabled={git.busy() || (!git.canCommit() && git.choice() !== "pull" && git.choice() !== "push" && git.choice() !== "createPr")}
          testID={id("action-primary")}
          menuLabel={t("git.action.label")}
          triggerTestID={id("action-menu")}
          busy={git.busy()}
          onPress={() => void git.primary()}
        >
          <MenuItem icon="commit" label={t("git.action.commit")} disabled={git.busy() || !git.info()?.canCommit}
            hint={git.info()?.canCommit ? undefined : t("git.menu.cleanTree")}
            onSelect={() => void git.commitOnly()} />
          <MenuItem testID={id("action-push-only")} icon="push" label={t("git.action.push")} disabled={git.busy() || !git.info()?.canPush}
            hint={git.info()?.canPush ? undefined : quick().pushHint()}
            onSelect={() => void git.pushOnly()} />
          <MenuItem testID={id("action-create-pr")} icon="pull-request" label={t("git.action.createPr")}
            disabled={git.busy() || !git.info()?.canCreatePr}
            hint={git.info()?.canCreatePr ? undefined : t("git.menu.prUnavailable")}
            onSelect={() => void git.createPr()} />
          <If when={git.output()}>
            <MenuSeparator />
            <MenuItem testID={id("push-output")} label={t("git.action.output")} onSelect={() => pushOutputOpen.set(true)} />
          </If>
        </SplitRow>
        <If when={git.busy() && !git.target()}>
          <GitProgress actions={git.progress()} />
        </If>
      </View>
      <CommitDialog git={git} thread={props.thread} />
      <PushOutputDialog git={git} open={pushOutputOpen()} onOpenChange={(next) => pushOutputOpen.set(next)} />
    </If>
  );
  return (
    <>
      <If when={initTarget()}>
        {(target) => <DetailRow icon={quick().icon} testID={id("action-initialize")}
          label={initializeGit.busy() ? t("git.action.initializing") : quick().label()}
          onPress={initializeGit.busy() ? undefined : () => void initializeGit(target())} />}
      </If>
      {repositoryActions}
    </>
  );
}
