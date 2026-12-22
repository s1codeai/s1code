import { openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { copyFeedback } from "../../shared/feedback";
import type { ForgeTargetView, PullRequestPanelView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Icon } from "../../ui/Icon";
import { Pop, Swap } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { SkeletonBar } from "../../ui/Skeleton";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { ageOf } from "./PullRequestContent";
import type { DetailProps } from "./PullRequestDetail";
import type { PullRequestReview } from "./PullRequestReview";
import { ReviewEdit } from "./ReviewFields";

const pillLook: Record<ReturnType<typeof pullRequestTone>, string> = {
  success: "bg-success/12",
  destructive: "bg-destructive/12",
  merged: "bg-merged/12",
  "3": "bg-surface-3",
};

function StatePill(props: { state: NonNullable<DetailProps["snapshot"]> | PullRequestPanelView }) {
  const tone = () => pullRequestTone(props.state);
  return (
    <Swap value={prState(props.state)}>
      <View testID="pr-state" class={`h-[22px] flex-row items-center gap-1 rounded-full pl-1.5 pr-2 ${pillLook[tone()]}`}>
        <Icon name={pullRequestIcon(props.state)} size={14} tone={tone()} />
        <Txt size="small" weight="medium" tone={tone() === "3" ? "2" : tone()}>{prState(props.state)}</Txt>
      </View>
    </Swap>
  );
}

function BranchName(props: { name: string; testID: string }) {
  const feedback = copyFeedback();
  return (
    <Pressable shape="branch" label={t("pr.copyBranch", { branch: props.name })} testID={props.testID}
      tooltip={<Tip label={t("pr.copyBranchHint")} detail={props.name} />}
      onPress={() => feedback.copy(props.name)}>
      <View class="relative min-w-0 shrink flex-row">
        <View class="min-w-0 shrink flex-row transition-opacity duration-100" classList={{ "opacity-0": feedback.copied() }}>
          <Txt size="code" lines={1} middle shrink tone="2" hoverTone="1">{props.name}</Txt>
        </View>
        <If when={feedback.copied()}>
          <Pop class="absolute inset-0 flex-row items-center justify-center gap-1" testID="pr-branch-copied">
            <Icon name="check" size={14} tone="success" />
            <If when={props.name.length > 12}><Txt size="small" tone="success">{t("toast.copied")}</Txt></If>
          </Pop>
        </If>
      </View>
    </Pressable>
  );
}

export function PullRequestHeader(props: {
  target: ForgeTargetView; url: string; title: string; author?: string; updatedAt?: string; loading: boolean;
  panel?: PullRequestPanelView; snapshot?: DetailProps["snapshot"]; review: PullRequestReview;
}) {
  const state = () => props.panel ?? props.snapshot;
  const author = () => props.panel?.author ?? props.author;
  const { review } = props;
  return (
    <View class="gap-2.5">
      <View class="h-[22px] min-w-0 flex-row items-center gap-2">
        <If when={state()?.state ? state() : undefined}>{(value) => <StatePill state={value()} />}</If>
        <Pressable shape="link" opensUrl label={t("pr.openOnGitHub")} testID="pr-open-web"
          tooltip={<Tip label={t("pr.openOnGitHub")} detail={props.target.repository} />} onPress={() => void openUrl(props.url)}>
          <View class="min-w-0 shrink flex-row items-center gap-1.5">
            <Txt size="small" tone="3" hoverTone="2" lines={1} shrink>{props.target.repository}</Txt>
            <Txt size="small" weight="medium" tone="2" tabular>{t("pr.number", { number: props.target.number })}</Txt>
          </View>
        </Pressable>
      </View>
      <ReviewEdit label={t("review.editTitle")} value={props.title} testID="pr-title-input" scope={review.scope()} hoverEdit
        allowed={review.writable() && props.panel?.permissions?.canEdit === true} save={(value) => review.update({ title: value.trim() })}>
        <Txt size="heading" weight="semibold" lines={2} shrink testID="pr-title">{props.title}</Txt>
      </ReviewEdit>
      <View class="min-h-[22px] min-w-0 flex-row flex-wrap items-center gap-x-2 gap-y-1">
        <If when={author()}>
          {(login) => <>
            <Avatar size={20} name={login()} src={props.panel?.avatarUrl} />
            <Txt size="small" weight="medium" lines={1} shrink testID="pr-author">{login()}</Txt>
          </>}
        </If>
        <If when={ageOf(props.panel?.updatedAt ?? props.updatedAt, "ago")}>{(age) => <Txt size="small" tone="3">{age()}</Txt>}</If>
        <If when={props.panel} else={<If when={props.loading}><View class="h-[22px] justify-center"><SkeletonBar class="h-2 w-40" /></View></If>}>
          {(value) => <View class="-ml-1 min-w-0 max-w-full shrink flex-row items-center gap-0.5" testID="pr-branches">
            <BranchName name={value().headBranch} testID="pr-head-branch" />
            <Icon name="arrow-right" size={14} tone="4" />
            <BranchName name={value().baseBranch} testID="pr-base-branch" />
          </View>}
        </If>
      </View>
    </View>
  );
}
