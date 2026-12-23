import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { moment } from "../../lib/reactive";
import { toolPanel } from "../../shared/layout";
import { canWriteSourceControl } from "../../store/session";
import type { GitQuickAction, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { Input } from "../../ui/Input";
import { MenuItem } from "../../ui/Menu";
import { SplitRow } from "../../ui/SplitRow";
import { fieldFocus, cardInset, noteField } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { askInComposer } from "../forge/handoff";
import { SummaryIcon, SummaryLine } from "./DetailsParts";
import { GitActionButton, runGitPrimary, type GitControls } from "./GitActions";
import { quickActions } from "./gitFlow";

const commits = new Set<GitQuickAction>(["commit", "commitPush", "commitPushPr"]);
const pushes = new Set<GitQuickAction>(["push", "pushCreatePr", "createPr"]);
const settled = new Set<GitQuickAction>(["merged", "upToDate", "noCommitsToPush"]);
const HANDED_MS = 4000;

export function ChangesFooter(props: { thread: ThreadView; controls: GitControls }) {
  const { git } = props.controls;
  const choice = () => git.choice();
  const busy = () => Boolean(git.runningAction() || git.activeProgress());
  const status = () => props.thread.gitStatus;
  const ahead = () => status()?.ahead ?? 0;
  const dirty = () => (status()?.dirtyFiles ?? 0) > 0;
  const merged = () => git.loading() ? status()?.pr?.state === "merged" : choice() === "merged";
  const pr = () => {
    const current = status()?.pr;
    return current?.state === (merged() ? "merged" : "open") ? current : undefined;
  };
  const tidy = () => pr() !== undefined && !dirty() && ahead() === 0 && !status()?.behind;
  const shared = () => !busy() && !git.failure() && (git.loading() ? tidy() : settled.has(choice()));
  const composes = () => (commits.has(git.runningAction() ?? choice()) || (git.loading() && dirty())) && canWriteSourceControl(props.thread) && !git.info()?.merging && !git.success();
  const handed = moment<true>(HANDED_MS);
  const resolve = () => {
    askInComposer(props.thread, t("changes.resolvePrompt"));
    handed.show(true);
  };
  return (
    <If when={!shared()} else={
      <If when={pr()}>
        {(current) => (
          <View class={cardInset.body} testID="changes-synced">
            <SummaryLine>
              <SummaryIcon><Icon name="check-circle" size={16} tone="success" /></SummaryIcon>
              <Txt lines={1} grow>{merged() ? t("changes.mergedInto", { number: current().number, base: current().baseBranch ?? "" })
                : t("changes.pushedTo", { number: current().number })}</Txt>
              <View class="-mr-2 shrink-0"><Button size="small" label={t("changes.viewPr")} testID="changes-view-pr" onPress={() => toolPanel.set("links")} /></View>
            </SummaryLine>
          </View>
        )}
      </If>
    }>
      <View testID="changes-summary-git" class={`min-w-0 ${cardInset.body}`}>
        <If when={pushes.has(choice()) && ahead() > 0 && !busy()}>
          <SummaryLine testID="changes-unpushed">
            <SummaryIcon><Icon name="commit" size={16} tone="3" /></SummaryIcon>
            <Txt lines={1} grow>{tn("changes.unpushed", ahead())}</Txt>
          </SummaryLine>
        </If>
        <View class="gap-1 pt-1">
          <If when={composes()}>
            <View class={`min-h-7 flex-row items-center ${noteField} ${fieldFocus}`}>
              <Input small variant="line" value={git.note()} disabled={busy()} testID="changes-commit-message" accessibilityLabel={t("git.action.message")}
                placeholder={git.info()?.canGenerate === false ? t("git.action.message") : t("changes.messageHint")}
                onChange={git.note.set} onSubmit={() => { if (git.canPrimary() && !git.busy()) runGitPrimary(props.controls); }} />
            </View>
          </If>
          <If when={choice() === "conflicts" && !busy()} else={<GitActionButton controls={props.controls} scope="tools" layout="soft" />}>
            <SplitRow layout="soft" icon="check" label={handed.value() ? t("pull.handed") : t("pull.resolve")} success={handed.value() === true}
              disabled={props.thread.archived || handed.value() === true} steady={handed.value() === true}
              testID="tools-git-resolve" menuLabel={t("git.action.options")} triggerTestID="tools-git-resolve-menu" onPress={resolve}>
              <MenuItem label={quickActions.conflicts.label()} icon="alert-circle" testID="tools-git-view-conflicts" onSelect={() => void git.primary()} />
            </SplitRow>
          </If>
        </View>
      </View>
    </If>
  );
}
