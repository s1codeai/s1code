import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { joinDots, joinList, tn } from "../../i18n/format";
import { DiffCounts } from "../../shared/DiffCounts";
import type { PostFileView, PostLinkView, PostView, PullRequestView, SurroundingsView, ThreadView, WorkstreamFileView } from "../../store/types";
import { GitHubLogo } from "../../ui/AgentLogo";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { ContextMenu } from "../../ui/Menu";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { itemFrame } from "../../ui/styles";
import { Txt } from "../../ui/Txt";
import { LinkMenu, pullThing } from "../forge/LinkItems";
import { openLink } from "../thread/open";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { WebLinkItems } from "../thread/WebLinks";
import { pullRequestStatus } from "../workbench/pullRequestStatus";
import { pullStep, type PullAction } from "../workbench/pullStep";
import { linkNumber } from "./feed";
import { ItemCard } from "./ItemCard";
import { showProjectFile, showProjectPull } from "./viewer";

const frame = `w-full overflow-hidden ${itemFrame}`;

export function PostFile(props: { project: ThreadView; post: PostView; file: PostFileView; entry?: WorkstreamFileView }) {
  return (
    <ItemCard project={props.project} path={props.file.path} file={props.file.file} entry={props.entry} missing={props.file.missing} size="post" testID={`feed-file-${props.file.path}`}
      onOpen={() => showProjectFile(props.project, props.file.file, props.post.threadId)} />
  );
}

const offered: Record<PullAction, boolean> = {
  merge: true, wait: false, fix: true, address: true, resolve: true, update: true, ready: true, review: false,
};
const offers = (["merge", "fix", "address", "resolve", "update", "ready"] as const satisfies readonly PullAction[]);

type Pull = { project: ThreadView; chat: ThreadView; pr: PullRequestView };

function PullStep(props: Pull) {
  const step = pullStep({ get thread() { return props.chat; }, get pr() { return props.pr; } });
  const action = () => {
    const kind = step.kind() ?? step.guess();
    return kind && offered[kind] ? kind : undefined;
  };
  const busy = () => Boolean(step.decisions.action.busyKind());
  return (
    <If when={!step.closed()}>
      <ControlRow height={24} spacing="mixed">
        <If when={step.armed()} else={
          <If when={action()}>
            {(kind) => <Button variant="outline" label={step.label(kind())} labels={offers.map(step.label)} busy={busy()} disabled={step.kind() === null || step.disabled(kind()) || busy()}
              testID={`feed-pr-${kind()}`} onPress={() => step.press(kind())} />}
          </If>
        }>
          <Button label={t("common.cancel")} testID="feed-pr-cancel" onPress={step.decisions.confirm.clear} />
          <Button variant="solid" label={t("pr.confirmMerge")} disabled={!step.settled()} testID="feed-pr-confirm" onPress={step.decisions.merge} />
        </If>
      </ControlRow>
    </If>
  );
}

function PostRow(props: { icon: JSX.Element; title: string; detail: JSX.Element; label: string; testID: string; opensUrl?: boolean; end?: JSX.Element; onPress: () => void }) {
  return (
    <View class={`flex-row items-center gap-2.5 px-3 py-2 ${frame}`}>
      <View class="min-w-0 flex-1">
        <Pressable shape="media" label={props.label} testID={props.testID} opensUrl={props.opensUrl} onPress={props.onPress}>
          <View class="flex-row items-center gap-2.5">
            {props.icon}
            <View class="min-w-0 flex-1">
              <Txt lines={1}>{props.title}</Txt>
              {props.detail}
            </View>
          </View>
        </Pressable>
      </View>
      {props.end}
    </View>
  );
}

export function PostPull(props: Pull) {
  const title = () => props.pr.title ?? t("pr.number", { number: props.pr.number });
  const open = () => showProjectPull(props.project, props.chat, props.pr);
  const row = () => (
    <PostRow testID={`feed-pr-${props.pr.number}`} label={title()} title={title()} onPress={open}
      icon={<Icon name={pullRequestIcon(props.pr)} tone={pullRequestTone(props.pr)} />}
      detail={
        <View class="min-w-0 flex-row items-center gap-1.5">
          <Txt size="small" tone="3" lines={1} shrink>{joinDots([t("pr.number", { number: props.pr.number }), pullRequestStatus(props.pr)])}</Txt>
          <If when={props.pr.additions != null && props.pr.deletions != null}><DiffCounts added={props.pr.additions ?? 0} removed={props.pr.deletions ?? 0} small /></If>
        </View>
      }
      end={<PullStep {...props} />} />
  );
  return <LinkMenu thing={pullThing(props.pr)} thread={props.chat} open={open} trigger={row()} />;
}

export function PostLink(props: { project: ThreadView; link: PostLinkView; name: string }) {
  const row = () => (
    <PostRow testID="feed-link" label={props.link.title} title={props.link.title} opensUrl onPress={() => openLink(props.link.url, undefined, props.project)}
      icon={<GitHubLogo tone="2" />}
      detail={<Txt size="small" tone="3" lines={1}>{joinDots([props.name, linkNumber(props.link.url) ?? t("feed.release")])}</Txt>} />
  );
  return <ContextMenu trigger={row()}><WebLinkItems thread={props.project} url={props.link.url} /></ContextMenu>;
}

export function PostAround(props: { around: SurroundingsView }) {
  const rows = () => [
    { label: t("watch.named"), names: props.around.named },
    { label: t("watch.found"), names: props.around.found },
  ].filter((row) => row.names.length > 0);
  return (
    <View class={`gap-1.5 px-3 py-2.5 ${frame}`} testID="feed-around">
      <Each of={rows()} key={(row) => row.label}>
        {(row) => (
          <View class="flex-row gap-3">
            <View class="w-14 shrink-0"><Txt size="small" tone="3">{row().label}</Txt></View>
            <View class="min-w-0 flex-1"><Txt size="small" tone="2">{joinList(row().names)}</Txt></View>
          </View>
        )}
      </Each>
      <If when={props.around.waits > 0}>
        <View class="flex-row gap-3">
          <View class="w-14 shrink-0"><Txt size="small" tone="3">{t("watch.upstream")}</Txt></View>
          <View class="min-w-0 flex-1"><Txt size="small" tone="2">{tn("watch.waits", props.around.waits)}</Txt></View>
        </View>
      </If>
    </View>
  );
}
