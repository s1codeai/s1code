import { signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import type { PullRequestChecksState, PullRequestReviewDecision, PullRequestState } from "../../store/types";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { ListItem } from "../../ui/ListItem";
import { Menu, MenuIconTrigger } from "../../ui/Menu";
import type { Tone } from "../../ui/styles";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { checkLooks } from "../sidebar/LinkLines";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { reviewDecisionLabels } from "./pullRequestStatus";

export type LinkRowProps = {
  icon: IconName;
  tone: Tone;
  reference: string;
  title: string;
  detail?: string;
  rest?: JSX.Element;
  menu?: { label: string; testID?: string; items: () => JSX.Element };
  rail?: boolean;
  current?: boolean;
  edge?: "panel" | "content";
  testID?: string;
  markID?: string;
  onPress: () => void;
};

export function LinkRow(props: LinkRowProps) {
  const held = signal(false);
  return (
    <View class={props.edge === "content" ? "px-1" : "px-2"}>
      <ListItem
        edge={props.edge ?? "panel"}
        label={props.title}
        accessibilityLabel={[props.reference, props.title, props.detail].filter(Boolean).join(", ")}
        testID={props.testID}
        selected={props.current === true || held()}
        holdHover={held()}
        actionsPinned={held()}
        actionsOverlay
        tooltip={<Tip label={props.title} detail={props.detail} />}
        leading={(
          <View class="flex-row items-center gap-2">
            <View class="relative size-4 items-center justify-center" testID={props.markID}>
              <If when={props.rail}>
                <View class="absolute -top-3 left-2 h-3 -translate-x-1/2 w-px bg-line-2" />
              </If>
              <Icon name={props.icon} size={16} tone={props.tone} />
            </View>
            <View class="min-w-9.5">
              <Txt tone="3" tabular lines={1}>{props.reference}</Txt>
            </View>
          </View>
        )}
        trailingLabel={props.rest}
        actions={props.menu ? (
          <Menu label={props.menu.label} align="end" onOpenChange={(open) => held.set(open)}
            trigger={<MenuIconTrigger icon="more" testID={props.menu.testID} />}>
            {props.menu.items()}
          </Menu>
        ) : undefined}
        onPress={props.onPress}
      />
    </View>
  );
}

function WatchingMark() {
  return (
    <View class="size-4 items-center justify-center" tooltip={<Tip label={t("pr.watching")} />} testID="linked-watching">
      <Icon name="bell" size={16} tone="3" />
    </View>
  );
}

export type PullRequestMarks = {
  state?: PullRequestState | null;
  isDraft: boolean;
  watching?: boolean;
  checksState?: PullRequestChecksState | null;
  reviewDecision?: PullRequestReviewDecision | null;
};

export function PullRequestRest(props: { pr: PullRequestMarks }) {
  const open = () => props.pr.state === "open";
  const review = () => open() && !props.pr.isDraft ? props.pr.reviewDecision : null;
  const checks = () => open() ? props.pr.checksState : null;
  return (
    <View class="flex-row items-center gap-1.5">
      <If when={review()}>
        {(decision) => (
          <View class="hidden @[480px]:flex">
            <Txt size="small" lines={1} tone={decision() === "changesRequested" ? "warning" : "3"}>{reviewDecisionLabels[decision()]()}</Txt>
          </View>
        )}
      </If>
      <If when={props.pr.watching}>
        <WatchingMark />
      </If>
      <If when={checks()}>
        {(state) => (
          <View class="size-4 items-center justify-center" testID={`linked-checks-${state()}`}>
            <Icon name={checkLooks[state()].icon} size={16} tone={checkLooks[state()].tone} />
          </View>
        )}
      </If>
    </View>
  );
}

export const pullRequestLook = (pr: Pick<PullRequestMarks, "state" | "isDraft">) =>
  ({ icon: pullRequestIcon(pr), tone: pullRequestTone(pr) });
