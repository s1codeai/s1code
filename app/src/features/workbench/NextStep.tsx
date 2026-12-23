import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { noteInput } from "../../lib/input";
import { reportAsync } from "../../shared/feedback";
import { detailsRowVisible } from "../../shared/layout";
import { isOnline } from "../../store/session";
import { resolveApproval } from "../../store/threads";
import type { ApprovalView, Decision, PullRequestView, ThreadView } from "../../store/types";
import type { IconName } from "../../ui/icons";
import { MenuItem } from "../../ui/Menu";
import { SplitRow, type SplitCancel } from "../../ui/SplitRow";
import { writeLabel } from "../forge/PullRequestActions";
import { membersOf, openMember, titleOf } from "./AgentCrew";
import { featuredMember } from "./crew";
import { GitActionButton, gitStepReady, runGitPrimary, type GitControls } from "./GitActions";
import { quickActions } from "./gitFlow";
import { linkAttention } from "./LinkedSummary";
import { pullStep, type PullAction, type PullStep } from "./pullStep";

type Step = { id: string; icon: IconName; label: string; tip?: string; disabled?: boolean; busy?: boolean; steady?: boolean; cancel?: SplitCancel; run: () => void };
type Source = "crew" | "pull" | "git";

const pullIcons: Record<PullAction, IconName> = {
  resolve: "alert-circle", fix: "reply", address: "reply", update: "refresh", review: "diff", ready: "pull-request", wait: "history", merge: "merged",
};
const pullLabels: Record<PullAction, (number: number) => string> = {
  resolve: (number) => t("tools.next.resolve", { number }),
  fix: (number) => t("tools.next.fix", { number }),
  ready: (number) => t("tools.next.ready", { number }),
  merge: (number) => t("tools.next.merge", { number }),
  address: (number) => t("tools.next.address", { number }),
  update: (number) => t("tools.next.update", { number }),
  review: (number) => t("tools.next.review", { number }),
  wait: (number) => t("tools.next.wait", { number }),
};
const early = new Set<PullAction>(["resolve", "fix", "address", "review"]);
const deciding = signal<string | null>(null);

function decide(approval: ApprovalView, decision: Decision) {
  if (deciding()) return;
  deciding.set(approval.requestId);
  void reportAsync(resolveApproval(approval, decision)).finally(() => deciding.set(null));
}

function crewSteps(thread: ThreadView): Step[] {
  if (!detailsRowVisible("subagents") || !isOnline(thread.envId)) return [];
  const waiting = membersOf(thread).filter((entry) => entry.requests > 0);
  const member = featuredMember(waiting.filter((entry) => entry.approval)) ?? featuredMember(waiting);
  if (!member) return [];
  const task = titleOf(member.thread);
  const view = () => openMember(member);
  const approval = member.approval;
  if (!approval) {
    const label = member.thread.pendingRequest === "approval" ? t("tools.reviewTask", { task }) : t("tools.answerTask", { task });
    return [{ id: "crew-open", icon: "reply", label, run: view }];
  }
  const busy = deciding() === approval.requestId;
  return [
    { id: "crew-allow", icon: "check", label: t("tools.allowTask", { task }), busy, disabled: busy, run: () => decide(approval, "allowOnce") },
    { id: "crew-deny", icon: "close", label: t("approval.deny"), disabled: busy, run: () => decide(approval, "deny") },
    { id: "crew-view", icon: "chat", label: t("tools.viewRequest"), run: view },
  ];
}

function pullSteps(step: PullStep | null): Step[] {
  const action = step?.kind();
  if (!step || !action) return [];
  const running = step.decisions.action.busyKind();
  const label = () => {
    if (running) return writeLabel[running]();
    return armed ? step.decisions.confirmText() : pullLabels[action](step.number());
  };
  const armed = step.armed();
  return [{
    steady: armed, cancel: armed ? { label: t("common.cancel"), testID: "tools-next-cancel", onPress: step.decisions.confirm.clear } : undefined,
    id: `pr-${action}`, icon: pullIcons[action], tip: step.tip(), busy: running !== undefined, label: label(),
    disabled: step.disabled(action) || running !== undefined || (armed && !step.settled()), run: () => step.press(action),
  }];
}

function gitSteps(controls: GitControls, showLoading: boolean): Step[] {
  if (!detailsRowVisible("git")) return [];
  if (!gitStepReady(controls)) {
    const status = controls.thread().gitStatus;
    if (!showLoading || !controls.git.loading() || !(status?.dirtyFiles || status?.ahead || status?.behind)) return [];
  }
  const quick = quickActions[controls.git.choice()];
  return [{ id: "git", icon: quick.icon, label: quick.label(), disabled: controls.git.busy(), run: () => runGitPrimary(controls) }];
}

function StepItems(props: { steps: Step[] }) {
  return (
    <Each of={props.steps} key={(step) => step.id}>
      {(step) => <MenuItem testID={`tools-next-${step().id}`} icon={step().icon} label={step().label} disabled={step().disabled}
        onSelect={step().run} />}
    </Each>
  );
}

function NextRow(props: { thread: ThreadView; controls: GitControls; pull: PullStep | null }) {
  const plan = computed(() => {
    const pull = pullSteps(props.pull);
    const action = props.pull?.kind();
    const asking = props.pull?.armed() || props.pull?.decisions.action.busyKind() !== undefined;
    const first = action && (asking || early.has(action)) ? pull : [];
    const later = first.length ? [] : pull;
    const crew = crewSteps(props.thread);
    const git = gitSteps(props.controls, crew.length === 0 && pull.length === 0);
    const order: [Source, Step[]][] = asking
      ? [["pull", first], ["crew", crew], ["git", git]]
      : [["crew", crew], ["pull", first], ["git", git], ["pull", later]];
    const filled = order.filter(([, steps]) => steps.length > 0);
    const [lead, ...after] = filled;
    const main = lead?.[1][0];
    if (!lead || !main) return null;
    const others = after.map(([, steps]) => steps[0]).filter((step): step is Step => step !== undefined);
    return { source: lead[0], main, rest: [...lead[1].slice(1), ...others] };
  });
  return (
    <If when={plan()}>
      {(next) => (
        <View class="shrink-0 pb-1" testID="tools-next" onTouchStart={(event) => {
          if (!next().main.cancel) return;
          noteInput();
          event.stopPropagation();
        }}>
          <If when={next().source === "git"} else={
            <SplitRow layout="next" icon={next().main.icon} label={next().main.label} tooltip={next().main.tip}
              disabled={next().main.disabled} busy={next().main.busy} steady={next().main.steady} cancel={next().main.cancel} testID={`tools-next-${next().main.id}`}
              menuLabel={t("tools.nextOptions")} menuHidden={next().rest.length === 0 || next().main.cancel !== undefined} triggerTestID="tools-next-menu"
              onPress={next().main.run}>
              <StepItems steps={next().rest} />
            </SplitRow>
          }>
            <GitActionButton controls={props.controls} scope="tools" layout="next"
              more={next().rest.length ? <StepItems steps={next().rest} /> : undefined} />
          </If>
        </View>
      )}
    </If>
  );
}

function PullNext(props: { thread: ThreadView; controls: GitControls; pr: PullRequestView }) {
  const pull = pullStep(props);
  return <NextRow thread={props.thread} controls={props.controls} pull={pull} />;
}

export function NextStep(props: { thread: ThreadView; controls: GitControls }) {
  const featured = () => {
    if (!detailsRowVisible("pr") || !isOnline(props.thread.envId)) return [];
    const pr = linkAttention(props.thread).candidate ?? props.thread.pullRequests.find((entry) => entry.state === "open");
    return pr ? [pr] : [];
  };
  return (
    <If when={featured().length > 0} else={<NextRow thread={props.thread} controls={props.controls} pull={null} />}>
      <Each of={featured()} key={(pr) => pr.url}>
        {(pr) => <PullNext thread={props.thread} controls={props.controls} pr={pr()} />}
      </Each>
    </If>
  );
}
