import { computed, keymap, openUrl, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { keptOpen } from "../../lib/kept";
import { watch } from "../../lib/reactive";
import { snapshotResource } from "../../lib/snapshot";
import { copyText } from "../../shared/feedback";
import { recentIssue } from "../../store/forge";
import { isOnline } from "../../store/session";
import type { ForgeTargetView, IssueCommentsLoad, IssueDetailView, IssueFailure, IssueLoad, IssuePullRequestView, IssueStateView, ThreadView } from "../../store/types";
import { Avatar } from "../../ui/Avatar";
import { Clamp } from "../../ui/Clamp";
import { Kbd } from "../../ui/Kbd";
import { Markdown } from "../../ui/Markdown";
import { Menu, MenuHeader, MenuIconTrigger, MenuItem } from "../../ui/Menu";
import { RefreshButton } from "../../ui/RefreshButton";
import { SkeletonBar } from "../../ui/Skeleton";
import { StatusPill, StatusPillTrigger } from "../../ui/StatusPill";
import { Txt } from "../../ui/Txt";
import { issueError } from "../thread/Issues";
import { openWebLink } from "../thread/open";
import { CommentField } from "./CommentField";
import { DetailBar, DetailScroll, foldFor, HideListItem, roomFor } from "./DetailLayout";
import { pausedUntil } from "./failures";
import { ForgeReference } from "./ForgeReference";
import { IssueActivity, useIssueActivityFilter } from "./IssueActivity";
import { IssueCard, type IssueCardSection } from "./IssueCard";
import { issueStateName, issueStatus } from "./IssueStatus";
import { useIssueWrites, type IssueWrites } from "./IssueWrites";
import { ageOf } from "./PullRequestContent";
import { usePanelPolling } from "./pullRequestReads";
import { delayedSkeleton, ReadFailure, ReadSkeleton } from "./ReadStates";
import { ReviewChat, useReviewChat } from "./ReviewChat";
import { issueDraft, setIssueDraft } from "./reviewDrafts";
import { ReviewEdit, ReviewReactions } from "./ReviewFields";
import { ReviewSection } from "./ReviewSection";
import { reviewEntryKey } from "./targets";

class IssueReadError extends Error {
  readonly reason: IssueFailure;

  readonly retryAt?: number | null;
  constructor(reason: IssueFailure, retryAt?: number | null) {
    super(reason);
    this.reason = reason;
    this.retryAt = retryAt;
  }
}

export function useIssueRead(query: () => string | null, read: (key: string) => Promise<IssueLoad>) {
  const data = snapshotResource(query, recentIssue, async (key) => {
    const result = await read(key);
    if (!result.detail) throw new IssueReadError(result.error ?? "failed", result.retryAt);
    return result;
  });
  const failure = (): IssueFailure | null => {
    const error = data.error();
    if (error instanceof IssueReadError) return error.reason;
    return error ? "failed" : null;
  };
  const detail = () => {
    const reason = failure();
    if (reason && reason !== "rateLimited" && reason !== "disconnected" && reason !== "failed") return undefined;
    return data()?.detail ?? undefined;
  };
  const retryAt = () => {
    const error = data.error();
    return error instanceof IssueReadError ? error.retryAt : null;
  };
  const held = computed<{ result: IssueLoad; at: number } | undefined>((previous) => {
    const result = data();
    if (!result?.detail) return previous;
    return previous?.result === result ? previous : { result, at: Date.now() };
  });
  const staleSince = () => {
    const saved = held();
    return data.error() && detail() ? saved?.at ?? null : null;
  };
  return { detail, failure, retryAt, staleSince, loading: data.loading, refetch: data.refetch };
}

const closingReasons = new Set(["Completed", "Not planned", "Duplicate"]);

function StatePill(props: { state: IssueStateView; states: IssueStateView[]; writes: IssueWrites }) {
  const closed = () => props.state.category === "closed";
  const choices = () => props.writes.canSetState()
    ? props.states.filter((state) => state.name !== props.state.name && !(closed() && closingReasons.has(state.name))) : [];
  const pill = () => ({ testID: "issue-state-menu", label: issueStateName(props.state), ...issueStatus(props.state) });
  const label = (state: IssueStateView) => closed() && state.name === "Open" ? t("review.reopen") : issueStateName(state);
  return <View class="shrink-0" testID="issue-current-state">
    <If when={choices().length} else={<StatusPill {...pill()} testID="issue-state" />}>
      <Menu label={t("issue.changeState")} trigger={<StatusPillTrigger {...pill()} />}>
        <If when={!closed()}><MenuHeader label={t("issue.changeTo")} /></If>
        <Each of={choices()} key={(state) => state.name}>
          {(state) => <MenuItem icon={issueStatus(state()).icon} label={label(state())} testID={`issue-state-${state().name}`} onSelect={() => void props.writes.setState(state())} />}
        </Each>
      </Menu>
    </If>
  </View>;
}

function IssueHeader(props: { title: string; author?: string | null; createdAt?: string; loading: boolean; scope: string; writes: IssueWrites }) {
  const { writes } = props;
  return <View class="gap-2.5">
    <ReviewEdit label={t("review.editTitle")} value={props.title} testID="issue-title-input" scope={props.scope} hoverEdit allowed={writes.can("canEdit")}
      save={(title) => writes.update({ title: title.trim() })}>
      <Txt size="heading" weight="semibold" lines={2} shrink testID="issue-title">{props.title}</Txt>
    </ReviewEdit>
    <View class="h-6 min-w-0 flex-row items-center gap-2">
      <If when={props.author}>
        {(login) => <>
          <Avatar size={20} name={login()} src={writes.avatarOf(login())} />
          <Txt size="small" weight="medium" lines={1} shrink testID="issue-author">{login()}</Txt>
        </>}
      </If>
      <If when={ageOf(props.createdAt, "ago")} else={<If when={props.loading}><SkeletonBar class="h-2 w-40" /></If>}>
        {(age) => <Txt size="small" tone="3">{t("issue.openedAgo", { age: age() })}</Txt>}
      </If>
    </View>
  </View>;
}

export type IssueSlots = {
  actions?: () => JSX.Element;
  primary?: (detail: IssueDetailView | undefined) => JSX.Element;
  menu?: () => JSX.Element;
};

export function IssueDetail(props: {
  target: ForgeTargetView;
  chatParent?: ThreadView;
  url: string;
  title?: string;
  author?: string;
  createdAt?: string;
  state?: IssueStateView;
  readKey: () => string;
  read: (key: string) => Promise<IssueLoad>;
  loadOlder: (cursor: string) => Promise<IssueCommentsLoad>;
  writable: boolean;
  onChanged?: () => void;
  onPullRequest: (pr: IssuePullRequestView) => void;
  slots: IssueSlots;
}) {
  const online = () => isOnline(props.target.envId);
  const key = computed(() => online() ? props.readKey() : null);
  const data = useIssueRead(key, props.read);
  const scope = () => reviewEntryKey({ kind: "issues", target: props.target, url: props.url });
  const writes = useIssueWrites({
    target: () => props.target, url: () => props.url, scope, readKey: key, allow: () => props.writable && !data.failure(),
    reading: { detail: data.detail, loading: data.loading, failed: () => data.failure() !== null, refetch: data.refetch },
    onChanged: () => props.onChanged?.(),
  });
  const { detail } = writes;
  const state = () => detail()?.state ?? props.state;
  const chat = useReviewChat(props, "issues");
  const asked = signal(false);
  const loading = () => data.loading() || writes.timelineLoading();
  watch(loading, (active) => { if (!active) asked.set(false); });
  usePanelPolling({ enabled: () => online() && detail()?.state.category === "open", waiting: () => false, loading, read: () => writes.refresh() });
  const refresh = () => {
    asked.set(true);
    writes.refresh();
  };
  const width = signal(0);
  const height = signal(0);
  const wide = () => roomFor(width()).wide;
  type Section = IssueCardSection | "description" | "activity";
  const openByDefault: Record<Section, () => boolean> = {
    assignees: wide, pullRequests: () => true, labels: wide, description: () => true, activity: () => true,
  };
  const kept = (section: Section) => keptOpen(() => `${scope()} ${section}`, openByDefault[section]);
  const opens: Record<Section, ReturnType<typeof keptOpen>> = {
    assignees: kept("assignees"), pullRequests: kept("pullRequests"), labels: kept("labels"), description: kept("description"), activity: kept("activity"),
  };
  const isOpen = (section: Section) => opens[section]();
  const toggle = (section: Section) => opens[section].update((open) => !open);
  const filter = useIssueActivityFilter();
  const unavailable = () => {
    if (!online()) return t("issue.offline");
    const reset = data.retryAt();
    return reset ? pausedUntil(reset, props.target.host) : issueError(data.failure() ?? "failed");
  };
  const showSkeleton = delayedSkeleton(() => online() && data.loading() && !detail());
  const number = () => t("pr.number", { number: props.target.number });
  keymap.bind("mod+shift+c", () => copyText(props.url, "link"));
  keymap.bind("mod+shift+k", () => copyText(number(), "number"));
  const card = () => <If when={detail()}>
    {(value) => <IssueCard detail={value()} writes={writes} bare={wide()} open={isOpen} toggle={toggle} onPullRequest={props.onPullRequest} />}
  </If>;
  const sections = (value: () => IssueDetailView) => <>
    <ReviewEdit label={t("pr.description")} value={value().body} testID="issue-description-input" scope={scope()} multiline
      section={{ open: isOpen("description"), toggle: () => toggle("description") }}
      allowed={writes.can("canEdit")} save={(body) => writes.update({ body })}>
      <View class="group relative gap-1">
        <If when={value().body} else={<Txt size="small" tone="3">{t("pr.noDescription")}</Txt>}>
          {(body) => <Clamp {...foldFor(height())} testID="pr-read-more" identity={props.url}><Markdown size="small" text={body()} onLinkPress={openWebLink} testID="issue-description" /></Clamp>}
        </If>
        <If when={writes.timeline()}>
          {(timeline) => <ReviewReactions values={writes.reactionsOf(timeline().reactions)} allowed={writes.can("canComment")}
            save={(content, reacted) => writes.react({ content, reacted })} />}
        </If>
      </View>
    </ReviewEdit>
    <ReviewSection label={t("issue.activity")} open={isOpen("activity")} toggle={() => toggle("activity")} actions={filter.menu()} testID="issue-activity">
      <If when={writes.timeline()?.canComment && props.writable}>
        <CommentField testID="issue-comment" scope={scope()} value={issueDraft(scope())} viewer={writes.viewer()} avatarUrl={writes.avatarOf(writes.viewer())}
          offline={!online()} ready={issueDraft(scope()).trim().length > 0 && writes.can("canComment")} changesTo={writes.nextState()?.category}
          onEdit={(body) => setIssueDraft(scope(), body)} send={(next) => void writes.sendComment(next !== undefined)} />
      </If>
      <View class="pt-1.5">
        <IssueActivity detail={value()} writes={writes} refreshing={data.loading()} shows={filter.shows} loadOlder={props.loadOlder} />
      </View>
    </ReviewSection>
  </>;
  return (
    <View class="@container relative min-h-0 min-w-0 flex-1" testID="issue-panel" onLayout={({ bounds }) => { width.set(bounds.size.width); height.set(bounds.size.height); }}>
      <DetailBar width={width()} title={<>
        <If when={state()}>{(value) => <StatePill state={value()} states={detail()?.states ?? []} writes={writes} />}</If>
        <ForgeReference url={props.url} repository={props.target.repository} number={number()} testID="issue-open-web" />
      </>}>
        {props.slots.actions?.()}
        <RefreshButton label={t("issue.refresh")} testID="issue-refresh" offline={!online()} refreshing={online() && asked()}
          staleSince={data.staleSince()} onPress={refresh} />
        <Menu label={t("issue.options")} align="end"
          trigger={<MenuIconTrigger icon="more" label={t("issue.options")} testID="issue-panel-options" />}>
          <MenuItem label={t("pr.openOnGitHub")} onSelect={() => void openUrl(props.url)} />
          <MenuItem label={t("issue.copyLink")} testID="issue-copy-link" trailing={<Kbd keys="mod+shift+c" />} onSelect={() => copyText(props.url, "link")} />
          <MenuItem label={t("issue.copyNumber")} testID="issue-copy-number" trailing={<Kbd keys="mod+shift+k" />} onSelect={() => copyText(number(), "number")} />
          {props.slots.menu?.()}
          <HideListItem />
        </Menu>
        {props.slots.primary?.(detail())}
      </DetailBar>
      <View class="relative min-h-0 min-w-0 flex-1">
        <DetailScroll testID="issue-scroll" wide={wide()} card={card}
          header={<IssueHeader title={detail()?.title ?? props.title ?? number()} author={detail()?.author ?? props.author} createdAt={detail()?.createdAt ?? props.createdAt}
            loading={showSkeleton()} scope={scope()} writes={writes} />}>
          <If when={detail()} else={
            <If when={data.failure() || !online()} else={<If when={showSkeleton()}><ReadSkeleton testID="issue-loading" /></If>}>
              <ReadFailure message={unavailable()} canRetry={online() && !loading()} retry={refresh} testID="issue-unavailable" />
            </If>
          }>
            {(value) => sections(value)}
          </If>
        </DetailScroll>
      </View>
      <ReviewChat chat={chat} />
    </View>
  );
}
