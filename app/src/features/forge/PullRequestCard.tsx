import { computed, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { keptOpen } from "../../lib/kept";
import type { PullRequestPanelTab, PullRequestPanelView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { IconButton } from "../../ui/IconButton";
import { Reveal, Swap } from "../../ui/motion";
import { Switch } from "../../ui/Switch";
import { Txt } from "../../ui/Txt";
import type { Tone } from "../../ui/styles";
import type { IconName } from "../../ui/icons";
import { checkKey, CheckMark, CheckRow, checksHeadline, checksState, reviewStatus, skippedChecks, sortedChecks } from "./PullRequestContent";
import type { PullRequestReview } from "./PullRequestReview";
import { failingCheck } from "./handoff";
import { CardPanel, CardRow, LabelsRow } from "./DetailCard";
import { CandidatePicker, usePicking } from "./ReviewFields";
import { ReviewSubmit } from "./ReviewCompose";

function FixLink(props: { label: string; review: PullRequestReview; testID: string; onPress: () => void }) {
  return <If when={props.review.handoff}>
    <Button label={props.label} testID={props.testID} disabled={!props.review.canRepair()} onPress={props.onPress} />
  </If>;
}

const shownChecks = 5;

function CheckList(props: { checks: PullRequestPanelView["checks"]; onFix?: (check: PullRequestPanelView["checks"][number]) => void }) {
  return (
    <Each of={props.checks} key={checkKey}>
      {(check) => <CheckRow check={check()} onFix={props.onFix} />}
    </Each>
  );
}

function ChecksRow(props: { panel: PullRequestPanelView; review: PullRequestReview; open: boolean; toggle: () => void; first?: boolean; bare: boolean; notes: boolean; rowRef?: (view: ViewRef) => void }) {
  const all = keptOpen(() => `${props.review.scope()} all-checks`);
  const checks = computed(() => sortedChecks(props.panel.checks));
  const failing = () => props.panel.checks.some(failingCheck);
  const status = () => checksState(props.panel.checks);
  const fix = () => props.review.canRepair() ? (check: PullRequestPanelView["checks"][number]) => props.review.fix({ check }) : undefined;
  const label = () => props.panel.checksComplete !== true && !props.panel.checks.length ? t("pr.checksIncomplete") : checksHeadline(props.panel.checks);
  const note = () => skippedChecks(props.panel.checks) && props.notes ? t("pr.skippedChecks", { count: skippedChecks(props.panel.checks) }) : undefined;
  const rest = () => checks().length - shownChecks;
  return (
    <CardRow testID="pr-checks" first={props.first} bare={props.bare} label={label()} note={note()} rowRef={props.rowRef}
      lead={<CheckMark status={status()} size={16} />}
      open={checks().length ? props.open : undefined} onPress={checks().length ? props.toggle : undefined}
      tail={<If when={failing()}><FixLink label={t("forge.fixCheck")} review={props.review} testID="pr-fix-checks" onPress={() => props.review.fix("checks")} /></If>}>
      <View class="-ml-2" classList={{ "-mr-2": props.bare }}>
        <If when={props.panel.checksComplete !== true}><View class="px-2 pb-1"><Txt tone="warning" size="small">{t("pr.checksIncomplete")}</Txt></View></If>
        <CheckList checks={checks().slice(0, shownChecks)} onFix={fix()} />
        <If when={rest() > 0}>
          <Reveal open={all()} animate content={<View><CheckList checks={checks().slice(shownChecks)} onFix={fix()} /></View>} />
          <View class="items-start pt-0.5">
            <Button size="small" testID="pr-checks-more" label={all() ? t("pr.showLess") : t("pr.showMore", { count: rest() })} labels={[t("pr.showLess"), t("pr.showMore", { count: rest() })]} onPress={() => all.update((value) => !value)} />
          </View>
        </If>
      </View>
    </CardRow>
  );
}

const reviewLook: Record<"approved" | "changes" | "waiting", { icon: IconName; tone: Tone }> = {
  approved: { icon: "check-circle", tone: "success" },
  changes: { icon: "alert-circle", tone: "warning" },
  waiting: { icon: "plus", tone: "3" },
};

function ReviewersRow(props: { panel: PullRequestPanelView; review: PullRequestReview; open: boolean; toggle: () => void; first?: boolean; bare: boolean; notes: boolean; rowRef?: (view: ViewRef) => void }) {
  const { review } = props;
  const picking = usePicking({
    get values() { return review.reviewers(); }, get allowed() { return review.canRequest(); }, save: review.saveReviewers,
  });
  const people = review.people;
  const count = (state: string) => people().filter((person) => person.state === state).length;
  const look = () => {
    if (count("CHANGES_REQUESTED") || props.panel.reviewDecision === "changesRequested") return "changes";
    return props.panel.reviewDecision === "approved" || (people().length > 0 && count("APPROVED") === people().length) ? "approved" : "waiting";
  };
  const label = () => {
    if (look() === "changes") return t("pr.changesRequested");
    const approved = count("APPROVED");
    if (approved) return tn("pr.approvals", approved);
    if (look() === "approved") return t("pr.approved");
    if (!people().length) return review.canRequest() ? t("pr.requestReview") : t("pr.noReviewers");
    return tn("pr.awaitingReviews", people().length);
  };
  const note = () => {
    const waiting = people().filter((person) => !person.state).length;
    return look() !== "waiting" && waiting && !props.open && props.notes ? tn("pr.awaitingShort", waiting) : undefined;
  };
  const press = () => {
    if (people().length) return props.toggle;
    return review.canRequest() ? () => picking.setOpen(true) : undefined;
  };
  return (
    <CardRow testID="pr-reviewers-row" first={props.first} bare={props.bare} label={label()} note={note()} rowRef={props.rowRef}
      lead={<Swap value={look()}>
        <If when={look() === "waiting" ? people()[0] : undefined} else={<Icon name={reviewLook[look()].icon} size={16} tone={reviewLook[look()].tone} />}>
          {(person) => <Avatar size={16} name={person().login} src={review.avatarOf(person().login)} />}
        </If>
      </Swap>}
      open={people().length ? props.open : undefined} onPress={press()}
      tail={<>
        <If when={look() === "changes"}><FixLink label={t("forge.fixCheck")} review={review} testID="pr-fix-review" onPress={() => review.fix("review")} /></If>
        <If when={review.canApprove() && !review.draft().lines.length}><ReviewSubmit review={review} trigger="row" /></If>
        <If when={review.canRequest()}>
          <CandidatePicker label={t("pr.requestReview")} testID="pr-reviewers" picking={picking} load={review.loadReviewers} loading={t("forge.loadingPeople")} />
        </If>
      </>}>
      <Each of={people()} key={(person) => person.login}>
        {(person) => {
          const removable = computed(() => review.canRequest() && review.reviewers().includes(person().login));
          return <View class="-ml-2" classList={{ "-mr-2": props.bare }}><ListItem label={person().login} focusable={removable()} actionsOverlay
            leading={<Avatar size={16} name={person().login} src={review.avatarOf(person().login)} />}
            trailingLabel={<Txt size="small" tone="3">{person().state ? reviewStatus(person().state ?? "") : t("pr.awaiting")}</Txt>}
            actions={removable() ? <IconButton icon="close" label={t("pr.removeReviewer", { name: person().login })}
              onPress={() => void review.saveReviewers(review.reviewers().filter((login) => login !== person().login), review.reviewers())} /> : undefined} /></View>;
        }}
      </Each>
    </CardRow>
  );
}

export type CardSection = Extract<PullRequestPanelTab, "checks" | "reviews"> | "labels";

export function PullRequestCard(props: {
  panel: PullRequestPanelView; review: PullRequestReview; labels: string[]; bare: boolean; notes: boolean;
  open: (section: CardSection) => boolean; toggle: (section: CardSection) => void;
  rowRef: (section: CardSection, view: ViewRef) => void;
}) {
  const conflicting = () => props.panel.state === "open" && (props.panel.focus === "conflicts" || props.panel.mergeability === "conflicting");
  const { review } = props;
  return (
    <CardPanel testID="pr-card" bare={props.bare}>
      <If when={conflicting()}>
        <CardRow testID="pr-conflicts" first bare={props.bare} label={t("pr.conflictsWith", { base: props.panel.baseBranch })}
          lead={<Icon name="alert-circle" size={16} tone="destructive" />}
          tail={<FixLink label={t("pr.resolve")} review={review} testID="pr-fix" onPress={() => review.fix("resolve")} />} />
      </If>
      <ReviewersRow panel={props.panel} review={review} first={!conflicting()} bare={props.bare} notes={props.notes}
        open={props.open("reviews")} toggle={() => props.toggle("reviews")} rowRef={(view) => props.rowRef("reviews", view)} />
      <ChecksRow panel={props.panel} review={review} bare={props.bare} notes={props.notes}
        open={props.open("checks")} toggle={() => props.toggle("checks")} rowRef={(view) => props.rowRef("checks", view)} />
      <LabelsRow testID="pr-labels" labels={props.labels} colors={review.labelColors()} allowed={review.canLabel()} load={review.loadLabels} save={review.saveLabels}
        bare={props.bare} open={props.open("labels")} toggle={() => props.toggle("labels")} />
      <If when={review.maintainers.offered()}>
        <CardRow testID="pr-maintainers" bare={props.bare} label={t("review.maintainerEdits")} lead={<Icon name="person" size={16} tone="3" />}
          tail={<Switch testID="pr-maintainers-switch" label={t("review.maintainerEdits")} checked={review.maintainers.edit()} disabled={!review.writable()}
            onChange={(allow) => void review.maintainers.toggle(allow)} />} />
      </If>
    </CardPanel>
  );
}
