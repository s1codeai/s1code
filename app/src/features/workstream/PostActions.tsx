import { untracked, View } from "nsh";
import { t } from "nsh/i18n";
import { formatClock } from "../../i18n/format";
import { confirmAndRun } from "../../shared/confirm";
import { copyText, reportAsync } from "../../shared/feedback";
import { openFollowing } from "../../shared/projectPanel";
import { threadOf } from "../../store/session";
import type { BasisKind, BasisView, PostStepView, PostView, PostVote, StepKind, ThreadView } from "../../store/types";
import { removePost, replyToPost, subjectsOf, takePostStep, votePost } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { ThumbButton } from "../../ui/ThumbButton";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { rowAge } from "../sidebar/view";
import type { PullAction, PullStep } from "../workbench/pullStep";
import type { FeedState } from "./feedState";
import { postItem, postText } from "./items";
import { chatTitle } from "./parts";
import { openPostLink } from "./postLink";
import { subjectName } from "./subjects";
import { talkAbout } from "./talk";
import { TaskMenuItem } from "./TaskMenuItem";
import { showProjectChat, showProjectPage } from "./viewer";

export type PostProps = { project: ThreadView; feed: FeedState; post: PostView };

const clock = (at: number) => formatClock(at, prefs().timeFormat === "12h" ? "12h" : "24h");

const pullIcons: Record<PullAction, IconName | null> = {
  merge: "merged", wait: null, fix: "tool", address: "chat", resolve: "branch", update: "refresh", ready: "check-circle", review: null,
};

function pullAction(step: PullStep): Exclude<PullAction, "wait" | "review"> | undefined {
  const kind = step.kind() ?? step.guess();
  return kind && kind !== "wait" && kind !== "review" ? kind : undefined;
}

export const hasPullStep = (step: PullStep | undefined) => !!step && !step.closed() && (step.armed() || pullAction(step) !== undefined);

const offers = Object.keys(pullIcons).filter((kind): kind is PullAction => pullIcons[kind as PullAction] !== null);

export function PullNext(props: { step: PullStep; framed?: boolean }) {
  const { step } = props;
  const look = () => props.framed ? { variant: "outline", labels: offers.map(step.label) } as const : { strong: true };
  const busy = () => Boolean(step.decisions.action.busyKind());
  return (
    <If when={step.armed()} else={
      <If when={pullAction(step)}>
        {(kind) => <Button {...look()} icon={props.framed ? undefined : pullIcons[kind()] ?? undefined} label={step.label(kind())} busy={busy()} disabled={step.kind() === null || step.disabled(kind()) || busy()}
          testID={`feed-pr-${kind()}`} onPress={() => step.press(kind())} />}
      </If>
    }>
      <Button quiet="3" label={t("common.cancel")} testID="feed-pr-cancel" onPress={step.decisions.confirm.clear} />
      <Button variant={props.framed ? "solid" : undefined} strong={!props.framed} icon={props.framed ? undefined : "merged"} label={t("pr.confirmMerge")} disabled={!step.settled()} testID="feed-pr-confirm" onPress={step.decisions.merge} />
    </If>
  );
}

type StepLook = { icon: IconName; label: (project: ThreadView, step: PostStepView) => string; text: () => string; taken: () => string };
const stepLooks: Record<StepKind, StepLook> = {
  open: { icon: "play", label: () => t("feed.step.open"), text: () => t("feed.stepText.open"), taken: () => t("feed.stepped.open") },
  tell: { icon: "steer", label: (project, step) => t("feed.step.tell", { title: step.threadId ? chatTitle(project, step.threadId) : "" }), text: () => t("feed.stepText.tell"), taken: () => t("feed.stepped.open") },
  follow: { icon: "bell", label: () => t("feed.step.follow"), text: () => "", taken: () => t("feed.stepped.follow") },
};

function StepNext(props: PostProps & { step: PostStepView }) {
  const look = () => stepLooks[props.step.kind];
  const chat = () => props.post.stepThread ? threadOf(props.post.stepThread, props.project.envId) : undefined;
  const take = () => {
    props.feed.hold();
    void reportAsync(takePostStep(props.project, props.post.postId, look().text()));
  };
  return (
    <If when={!props.post.stepped} else={
      <If when={chat()} else={<Button icon="check" quiet="3" steady disabled label={look().taken()} testID="feed-stepped" />}>
        {(thread) => <Button icon="check" quiet="3" label={t("feed.stepped.chat")} testID="feed-step-chat" onPress={() => showProjectChat(props.project, thread())} />}
      </If>
    }>
      <Button strong cut icon={look().icon} label={look().label(props.project, props.step)} testID={`feed-step-${props.step.kind}`} onPress={take} />
    </If>
  );
}

function IdeaNext(props: PostProps) {
  const start = () => {
    props.feed.hold();
    void reportAsync(replyToPost(props.project, props.post.postId, t("feed.startMessage")));
  };
  return (
    <If when={!props.post.answered} else={<Button icon="check" quiet="3" steady disabled label={t("feed.started")} testID="feed-idea-started" />}>
      <Button strong icon="play" label={t("feed.start")} testID="feed-idea-start" onPress={start} />
    </If>
  );
}

const thumbLabels: Record<PostVote, { rest: () => string; on: () => string }> = {
  up: { rest: () => t("feed.useful"), on: () => t("feed.usefulUndo") },
  down: { rest: () => t("feed.useless"), on: () => t("feed.uselessUndo") },
};

function Vote(props: PostProps & { vote: PostVote }) {
  const on = () => props.post.vote === props.vote;
  return (
    <ThumbButton thumb={props.vote} on={on()} label={thumbLabels[props.vote][on() ? "on" : "rest"]()} testID={`feed-vote-${props.vote}-${props.post.postId}`}
      onPress={() => {
        props.feed.hold();
        void reportAsync(votePost(props.project, props.post.postId, on() ? null : props.vote));
      }} />
  );
}

const subjectOf = ({ envId, threadId }: ThreadView, topic: string) =>
  subjectsOf({ envId, threadId }).find((subject) => subject.topic === topic) ?? { topic };

type Why = { icon: IconName; text: (project: ThreadView, basis: BasisView) => string; open?: (project: ThreadView, basis: BasisView) => void };
const whys: Record<BasisKind, Why | null> = {
  chat: {
    icon: "chat",
    text: (project, basis) => t("feed.basis.chat", { title: basis.threadId ? chatTitle(project, basis.threadId) : "" }),
    open: (project, basis) => {
      const chat = basis.threadId && threadOf(basis.threadId, project.envId);
      if (chat) showProjectChat(project, chat);
    },
  },
  memory: { icon: "history", text: (_, basis) => t("feed.basis.memory", { text: basis.text ?? "" }), open: (project, basis) => showProjectPage(project, { kind: "memory", text: basis.text ?? undefined }) },
  brief: { icon: "details", text: (_, basis) => t("feed.basis.brief", { text: basis.text ?? "" }), open: (project) => showProjectPage(project, { kind: "brief" }) },
  place: { icon: "tag", text: (_, basis) => t("feed.basis.place", { text: basis.text ?? "" }) },
  repository: { icon: "branch", text: () => t("feed.basis.repository") },
  topic: {
    icon: "tag",
    text: (project, basis) => t("feed.basis.topic", { topic: subjectName(subjectOf(project, basis.text ?? "")) }),
    open: (project) => openFollowing(project, true),
  },
  lookAround: null,
  day: null,
};

const removeAsked = (project: ThreadView, post: PostView) => confirmAndRun({
  title: t("feed.removeTitle"),
  body: t("feed.removeBody"),
  action: t("feed.remove"),
  destructive: true,
}, () => removePost(project, post.postId));

export function PostMenu(props: { project: ThreadView; post: PostView }) {
  const { chat, url, why } = untracked(() => ({
    chat: props.post.threadId === props.project.threadId ? undefined : threadOf(props.post.threadId, props.project.envId),
    url: props.post.url ?? undefined,
    why: props.post.basis ? { look: whys[props.post.basis.kind], basis: props.post.basis } : undefined,
  }));
  return (
    <>
      <If when={url}>{(address) => <MenuItem icon="external" label={t("feed.openOriginal")} testID="feed-menu-original" onSelect={() => openPostLink(props.project, props.post, address())} />}</If>
      <If when={chat}>{(thread) => <MenuItem icon="chat" label={t("feed.openSourceChat")} testID="feed-menu-open" onSelect={() => showProjectChat(props.project, thread())} />}</If>
      <If when={why?.look}>
        {(look) => <MenuItem icon={look().icon} label={why ? look().text(props.project, why.basis) : ""} disabled={!look().open} testID="feed-menu-why" onSelect={() => why && look().open?.(props.project, why.basis)} />}
      </If>
      <MenuItem icon="copy" label={t("feed.copyText")} testID="feed-menu-copy" onSelect={() => copyText(postText(props.post), null)} />
      <TaskMenuItem project={props.project} text={() => postText(props.post)} testID="feed-menu-task" />
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("feed.remove")} asks testID="feed-menu-remove" onSelect={() => void removeAsked(props.project, props.post)} />
    </>
  );
}

export function PostActions(props: PostProps & { pull?: PullStep }) {
  const id = () => props.post.postId;
  const talk = () => talkAbout(props.project, postItem(props.project.threadId, props.post));
  const pull = () => hasPullStep(props.pull) ? props.pull : undefined;
  const step = () => {
    const next = props.post.step;
    return next && (next.kind !== "tell" || props.post.stepped || threadOf(next.threadId ?? "", props.project.envId)) ? next : undefined;
  };
  const idea = () => props.post.kind === "idea";
  const alone = () => !pull() && !step() && !idea();
  return (
    <ControlRow height={28} place="messageStart" class="w-full pt-1.5" testID={`feed-actions-${id()}`}>
      <Vote {...props} vote="up" />
      <Vote {...props} vote="down" />
      <If when={alone()} else={<IconButton icon="chat" label={t("talk.about")} tip={{ placement: "top" }} testID={`feed-talk-${id()}`} onPress={talk} />}>
        <Button icon="chat" quiet="3" label={t("feed.discuss")} accessibilityLabel={t("talk.about")} testID={`feed-talk-${id()}`} onPress={talk} />
      </If>
      <View class="min-w-0 flex-1 flex-row items-center">
        <If when={pull()} else={
          <If when={step()} else={<If when={idea()}><IdeaNext {...props} /></If>}>{(next) => <StepNext {...props} step={next()} />}</If>
        }>
          {(next) => <PullNext step={next()} />}
        </If>
      </View>
      <View class="shrink-0 pr-1" tooltip={<Tip label={clock(props.post.at)} placement="top" />}><Txt size="small" tone="4" tabular lines={1} testID={`feed-time-${id()}`}>{rowAge(props.post.at)}</Txt></View>
      <Menu label={t("feed.more")} align="end" trigger={<MenuIconTrigger icon="more" label={t("feed.more")} testID={`feed-post-${id()}-more`} />}>
        <PostMenu project={props.project} post={props.post} />
      </Menu>
    </ControlRow>
  );
}
