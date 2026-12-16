import { View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { joinParts, tn } from "../../i18n/format";
import { setDrawerOpen } from "../../shared/dialogs";
import { openIssue, openPullRequest, openWorkbench } from "../../shared/panes";
import type { IssueStateView, PullRequestView, ThreadIssueView, ThreadView } from "../../store/types";
import { Button } from "../../ui/Button";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { InteractiveHoverCard } from "../../ui/InteractiveHoverCard";
import { hoverWidth } from "../../ui/layout";
import { Pressable } from "../../ui/Pressable";
import type { Tone } from "../../ui/styles";
import { LineMark, Txt } from "../../ui/Txt";
import { ageOf } from "../forge/PullRequestContent";
import { issueStatus } from "../forge/IssueStatus";
import { revealThread } from "../shell/navigation";
import { prState, pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { issueStateName, useIssueDetail } from "../workbench/IssuePanel";
import { loadPanel } from "../workbench/PullRequestPanel";

type Link = ThreadIssueView | PullRequestView;
const visibleCount = 8;

export function LinkedBadge(props: { thread: ThreadView; links: Link[]; label: string; trigger: JSX.Element }) {
  const open = (link?: Link) => {
    revealThread(props.thread);
    setDrawerOpen(false);
    if (!link) openWorkbench("linked");
    else if ("key" in link) openIssue(props.thread, link);
    else openPullRequest(props.thread, link);
  };
  return <InteractiveHoverCard label={props.label} trigger={props.trigger} placement="right" align="start"
    delay={200} onPointerPress={() => open(props.links.length === 1 ? props.links[0] : undefined)}>
    {(close, first) => <View class="gap-0.5 p-1" style={{ width: hoverWidth(320) }}>
      <Each of={props.links.slice(0, visibleCount)} key={(link) => link.url}>
        {(link) => {
          const item = link();
          const spec = { thread: props.thread,
            onOpen: () => { close(); open(link()); },
            first: item.url === props.links[0]?.url ? first : undefined };
          return "key" in item ? <IssuePreview {...spec} issue={item} /> : <PullPreview {...spec} pr={item} />;
        }}
      </Each>
      <If when={props.links.length > visibleCount}>
        <Button size="small" label={t("forge.linkedOverflow", { count: props.links.length - visibleCount })}
          onPress={() => { close(); open(); }} />
      </If>
    </View>}
  </InteractiveHoverCard>;
}

type PreviewProps = { thread: ThreadView; onOpen: () => void; first?: (view: ViewRef) => void };

const issueLabel = (state?: IssueStateView) => state ? issueStateName(state) : undefined;

function IssuePreview(props: PreviewProps & { issue: ThreadIssueView }) {
  const read = useIssueDetail(props);
  const detail = read.detail;
  const state = () => detail()?.state;
  return <Preview icon={issueStatus(state()).icon} tone={issueStatus(state()).tone} number={props.issue.displayKey}
    title={detail()?.title ?? props.issue.title} first={props.first} onOpen={props.onOpen}
    meta={joinParts([detail()?.author, props.issue.key.scope, issueLabel(state()), ageOf(detail()?.updatedAt),
      detail() ? tn("issue.commentCount", detail()?.commentCount ?? 0) : undefined].filter((part): part is string => Boolean(part)))} />;
}

function PullPreview(props: PreviewProps & { pr: PullRequestView }) {
  const read = loadPanel(props, () => "description", () => null);
  const panel = () => read()?.panel;
  const live = () => panel() ?? props.pr;
  const comments = () => panel()?.commentCount ?? props.pr.commentCount;
  return <Preview icon={pullRequestIcon(live())} tone={pullRequestTone(live())} number={t("pr.number", { number: props.pr.number })}
    title={live().title ?? props.pr.repository} first={props.first} onOpen={props.onOpen}
    meta={joinParts([panel()?.author, props.pr.repository, prState(live()), ageOf(panel()?.updatedAt ?? props.pr.updatedAt),
      comments() != null ? tn("issue.commentCount", comments() ?? 0) : undefined].filter((part): part is string => Boolean(part)))} />;
}

function Preview(props: {
  icon: IconName; tone: Tone; number: string; title: string; meta: string;
  first?: (view: ViewRef) => void; onOpen: () => void;
}) {
  return <Pressable shape="row" label={props.title} buttonRef={props.first} onPress={props.onOpen}>
    <View class="min-w-0 flex-row items-start gap-1.5 p-1.5">
      <LineMark size="code"><Icon name={props.icon} size={14} tone={props.tone} /></LineMark>
      <View class="min-w-0 flex-1 gap-0.5">
        <View class="min-w-0 flex-row items-center gap-1">
          <Txt size="code" tone="3">{props.number}</Txt>
          <Txt lines={1} shrink>{props.title}</Txt>
        </View>
        <Txt size="small" tone="3" lines={2}>{props.meta}</Txt>
      </View>
    </View>
  </Pressable>;
}
