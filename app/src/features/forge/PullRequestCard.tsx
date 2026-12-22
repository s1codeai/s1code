import { computed, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import type { PullRequestPanelTab, PullRequestPanelView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import { ListItem } from "../../ui/ListItem";
import { IconButton } from "../../ui/IconButton";
import { Chevron, Pop, Reveal, Spinner, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import type { Tone } from "../../ui/styles";
import type { IconName } from "../../ui/icons";
import { checkKey, CheckMark, CheckRow, checksHeadline, checksState, reviewStatus, skippedChecks, sortedChecks } from "./PullRequestContent";
import type { PullRequestReview } from "./PullRequestReview";
import { failingCheck } from "./handoff";
import { CandidatePicker, LabelDot, usePicking } from "./ReviewFields";
import { ReviewSubmit } from "./ReviewCompose";

function CardRow(props: {
  lead: JSX.Element; label: string; note?: string; open?: boolean; onPress?: () => void; tail?: JSX.Element; children?: JSX.Element;
  first?: boolean; bare: boolean; testID: string; rowRef?: (view: ViewRef) => void;
}) {
  return (
    <View testID={props.testID} ref={props.rowRef}>
      <If when={!props.first}><View class="h-px bg-line-1" classList={{ "mx-3": !props.bare }} /></If>
      <View class="group h-[38px] min-w-0 flex-row items-center gap-1" classList={{ "pl-3 pr-2": !props.bare }}>
        <Pressable shape="fill" label={props.label} expanded={props.open} disabled={!props.onPress} keepDisabledOpacity
          testID={`${props.testID}-toggle`} onPress={() => props.onPress?.()}>
          <View class="min-w-0 flex-1 flex-row items-center gap-2.5">
            <View class="size-4 shrink-0 items-center justify-center">{props.lead}</View>
            <View class="min-w-0 shrink flex-row items-center gap-1.5">
              <Txt lines={1} shrink>{props.label}</Txt>
              <Txt size="small" tone="3" lines={1} shrink tabular>{props.note}</Txt>
              <If when={props.open !== undefined}>
                <View class="opacity-0 group-hover:opacity-100 group-focus-within:opacity-100" classList={{ "opacity-100": props.open === true }}>
                  <Chevron open={props.open === true} size={12} />
                </View>
              </If>
            </View>
          </View>
        </Pressable>
        {props.tail}
      </View>
      <If when={props.open !== undefined}>
        <Reveal open={props.open === true} animate content={
          <View class="pb-2" classList={{ "pl-[38px] pr-2": !props.bare }}>{props.children}</View>
        } />
      </If>
    </View>
  );
}

function FixLink(props: { label: string; review: PullRequestReview; testID: string; onPress: () => void }) {
  return <If when={props.review.handoff}>
    <Button size="small" label={props.label} testID={props.testID} disabled={!props.review.canRepair()} onPress={props.onPress} />
  </If>;
}

const shownChecks = 5;

function ChecksRow(props: { panel: PullRequestPanelView; review: PullRequestReview; durations: ReadonlyMap<string, number>; open: boolean; toggle: () => void; first?: boolean; bare: boolean; notes: boolean; rowRef?: (view: ViewRef) => void }) {
  const all = signal(false);
  const checks = computed(() => sortedChecks(props.panel.checks));
  const failing = () => props.panel.checks.some(failingCheck);
  const status = () => checksState(props.panel.checks);
  const fix = () => props.review.canRepair() ? (check: PullRequestPanelView["checks"][number]) => props.review.fix({ check }) : undefined;
  const label = () => props.panel.checksComplete !== true && !props.panel.checks.length ? t("pr.checksIncomplete") : checksHeadline(props.panel.checks);
  const note = () => skippedChecks(props.panel.checks) && props.notes ? t("pr.skippedChecks", { count: skippedChecks(props.panel.checks) }) : undefined;
  const list = (rows: PullRequestPanelView["checks"]) => <Each of={rows} key={checkKey}>
    {(check) => <CheckRow check={check()} onFix={fix()} duration={props.durations.get(check().runId ?? "") ?? props.durations.get(check().name)} />}
  </Each>;
  const rest = () => checks().length - shownChecks;
  return (
    <CardRow testID="pr-checks" first={props.first} bare={props.bare} label={label()} note={note()} rowRef={props.rowRef}
      lead={<Swap value={status()}><If when={status() === "pending"} else={<CheckMark status={status()} size={16} />}><Spinner size={16} tone="warning" /></If></Swap>}
      open={checks().length ? props.open : undefined} onPress={checks().length ? props.toggle : undefined}
      tail={<If when={failing()}><FixLink label={t("forge.fixCheck")} review={props.review} testID="pr-fix-checks" onPress={() => props.review.fix("checks")} /></If>}>
      <View class="-ml-2">
        <If when={props.panel.checksComplete !== true}><View class="px-2 pb-1"><Txt tone="warning" size="small">{t("pr.checksIncomplete")}</Txt></View></If>
        {list(checks().slice(0, shownChecks))}
        <If when={rest() > 0}>
          <Reveal open={all()} animate content={<View>{list(checks().slice(shownChecks))}</View>} />
          <View class="items-start pt-0.5">
            <Button size="small" testID="pr-checks-more" label={all() ? t("pr.showLess") : t("pr.showMore", { count: rest() })} onPress={() => all.update((value) => !value)} />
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
          const removable = () => review.canRequest() && review.reviewers().includes(person().login);
          return <View class="-ml-2"><ListItem label={person().login} focusable={removable()} actionsOverlay
            leading={<Avatar size={16} name={person().login} src={review.avatarOf(person().login)} />}
            trailingLabel={<Txt size="small" tone="3">{person().state ? reviewStatus(person().state ?? "") : t("pr.awaiting")}</Txt>}
            actions={removable() ? <IconButton size={24} iconSize={14} icon="close" label={t("pr.removeReviewer", { name: person().login })}
              onPress={() => void review.saveReviewers(review.reviewers().filter((login) => login !== person().login), review.reviewers())} /> : undefined} /></View>;
        }}
      </Each>
    </CardRow>
  );
}

function LabelsRow(props: { labels: string[]; review: PullRequestReview; open: boolean; toggle: () => void; bare: boolean }) {
  const { review } = props;
  const picking = usePicking({
    get values() { return props.labels; }, get allowed() { return review.canLabel(); }, save: review.saveLabels,
  });
  const color = (name: string) => review.labelColors().find((label) => label.name === name)?.color;
  const press = () => {
    if (props.labels.length) return props.toggle;
    return review.canLabel() ? () => picking.setOpen(true) : undefined;
  };
  const empty = () => review.canLabel() ? t("pr.addLabels") : t("pr.noLabels");
  return (
    <CardRow testID="pr-labels-row" bare={props.bare} label={props.labels.length ? tn("pr.labelCount", props.labels.length) : empty()}
      lead={<Icon name="tag" size={16} tone="3" />} open={props.labels.length ? props.open : undefined} onPress={press()}
      tail={<If when={review.canLabel()}>
        <CandidatePicker label={t("pr.addLabels")} testID="pr-labels" picking={picking} load={review.loadLabels} />
      </If>}>
      <View class="flex-row flex-wrap gap-1.5">
        <Each of={props.labels} key={(name) => name}>
          {(name) => <Pop class="group h-6 min-w-0 max-w-full flex-row items-center gap-1.5 rounded-full bg-surface-2 pl-2.5 pr-1">
            <LabelDot color={color(name())} />
            <Txt size="small" tone="2" lines={1} shrink>{name()}</Txt>
            <If when={review.canLabel()} else={<View class="w-1" />}>
              <IconButton size={20} iconSize={14} icon="close" label={t("pr.removeLabel", { name: name() })}
                onPress={() => void review.saveLabels(props.labels.filter((label) => label !== name()), props.labels)} />
            </If>
          </Pop>}
        </Each>
      </View>
    </CardRow>
  );
}

export type CardSection = Extract<PullRequestPanelTab, "checks" | "reviews"> | "labels";

export function PullRequestCard(props: {
  panel: PullRequestPanelView; review: PullRequestReview; labels: string[]; durations: ReadonlyMap<string, number>; bare: boolean; notes: boolean;
  open: (section: CardSection) => boolean; toggle: (section: CardSection) => void;
  rowRef: (section: CardSection, view: ViewRef) => void;
}) {
  const conflicting = () => props.panel.state === "open" && (props.panel.focus === "conflicts" || props.panel.mergeability === "conflicting");
  const { review } = props;
  return (
    <View testID="pr-card" classList={{ "rounded-(--radius-card) border border-line-1 bg-surface-1": !props.bare }}>
      <If when={conflicting()}>
        <CardRow testID="pr-conflicts" first bare={props.bare} label={t("pr.conflictsWith", { base: props.panel.baseBranch })}
          lead={<Icon name="alert-circle" size={16} tone="destructive" />}
          tail={<FixLink label={t("pr.resolve")} review={review} testID="pr-fix" onPress={() => review.fix("resolve")} />} />
      </If>
      <ReviewersRow panel={props.panel} review={review} first={!conflicting()} bare={props.bare} notes={props.notes}
        open={props.open("reviews")} toggle={() => props.toggle("reviews")} rowRef={(view) => props.rowRef("reviews", view)} />
      <ChecksRow panel={props.panel} review={review} durations={props.durations} bare={props.bare} notes={props.notes}
        open={props.open("checks")} toggle={() => props.toggle("checks")} rowRef={(view) => props.rowRef("checks", view)} />
      <LabelsRow labels={props.labels} review={review} bare={props.bare} open={props.open("labels")} toggle={() => props.toggle("labels")} />
    </View>
  );
}
