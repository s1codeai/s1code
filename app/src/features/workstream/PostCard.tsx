import { createMotion, untracked, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { formatClock } from "../../i18n/format";
import { confirmAndRun } from "../../shared/confirm";
import { copyText, reportAsync } from "../../shared/feedback";
import { threadTitle } from "../../shared/names";
import { projectAim, reachedProjectAim } from "../../shared/projectPanel";
import { watch } from "../../lib/reactive";
import { nextFrame } from "../../lib/timers";
import { landed, moving, Reveal, Swap } from "../../ui/motion";
import { threadOf } from "../../store/session";
import type { BasisKind, BasisView, PostStepView, PostView, PostVote, StepKind, ThreadView } from "../../store/types";
import { removePost, replyToPost, takePostStep, votePost } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { Clamp } from "../../ui/Clamp";
import { ControlRow } from "../../ui/ControlRow";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import type { IconName } from "../../ui/icons";
import { ContextMenu, Menu, MenuIconTrigger, MenuItem, MenuSeparator } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { ThumbButton } from "../../ui/ThumbButton";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { rowAge } from "../sidebar/view";
import { prefs } from "../settings/prefs";
import { plainMarkdown } from "../thread/preview";
import { linkOwner } from "./actions";
import { shortName, sourceOf } from "./feed";
import type { FeedState } from "./feedState";
import { postItem, postText, postTitle } from "./items";
import { chatTitle, Face, OutsideFace } from "./parts";
import { PostAround, PostFile, PostLink, PostPull } from "./PostParts";
import { talkAbout } from "./talk";
import { showProjectChat, showProjectPage } from "./viewer";
import { TaskMenuItem } from "./TaskMenuItem";

const BODY_HEIGHT = 66;
const BODY_SLACK = 10;
const DOT = "·";

const clock = (at: number) => formatClock(at, prefs().timeFormat === "12h" ? "12h" : "24h");

type CardProps = { project: ThreadView; feed: FeedState; post: PostView };

const basisLooks: Record<BasisKind, { icon?: IconName; text: (project: ThreadView, basis: BasisView) => string; open?: (project: ThreadView, post: PostView) => void }> = {
  chat: {
    icon: "chat",
    text: (project, basis) => t("feed.basis.chat", { title: basis.threadId ? chatTitle(project, basis.threadId) : "" }),
    open: (project, post) => {
      const chat = post.basis?.threadId && threadOf(post.basis.threadId, project.envId);
      if (chat) showProjectChat(project, chat);
    },
  },
  memory: {
    icon: "history",
    text: (_, basis) => t("feed.basis.memory", { text: basis.text ?? "" }),
    open: (project, post) => showProjectPage(project, { kind: "memory", text: post.basis?.text ?? undefined }),
  },
  brief: { icon: "details", text: (_, basis) => t("feed.basis.brief", { text: basis.text ?? "" }), open: (project) => showProjectPage(project, { kind: "brief" }) },
  place: { icon: "tag", text: (_, basis) => t("feed.basis.place", { text: basis.text ?? "" }), open: (project, post) => showSource(project, post) },
  repository: { icon: "branch", text: () => t("feed.basis.repository"), open: (project, post) => showSource(project, post) },
  lookAround: { icon: "search", text: () => t("feed.basis.lookAround"), open: (project) => showProjectPage(project, { kind: "watch" }) },
  day: { text: () => t("watch.daily") },
};

const showSource = (project: ThreadView, post: PostView) => showProjectPage(project, { kind: "watch", watchId: post.source?.watchId });

function BasisLine(props: { project: ThreadView; post: PostView; basis: BasisView }) {
  const look = () => basisLooks[props.basis.kind];
  const text = () => look().text(props.project, props.basis);
  const line = () => (
    <View class="w-full flex-row items-center gap-3">
      <View class="w-8 shrink-0 items-end pr-0.5"><If when={look().icon}>{(icon) => <Icon name={icon()} size={14} tone="3" />}</If></View>
      <View class="min-w-0 flex-1"><Txt size="small" tone="3" lines={1}>{text()}</Txt></View>
    </View>
  );
  return (
    <View class="pb-0.5" testID={`feed-basis-${props.post.postId}`}>
      <If when={look().open} else={line()}>{(open) => <Pressable shape="fill" label={text()} onPress={() => open()(props.project, props.post)}>{line()}</Pressable>}</If>
    </View>
  );
}

const stepLabels: Record<StepKind, (project: ThreadView, step: PostStepView) => string> = {
  open: () => t("feed.step.open"),
  tell: (project, step) => t("feed.step.tell", { title: step.threadId ? chatTitle(project, step.threadId) : "" }),
  follow: () => t("feed.step.follow"),
};
const stepTexts: Record<StepKind, () => string> = {
  open: () => t("feed.stepText.open"),
  tell: () => t("feed.stepText.tell"),
  follow: () => "",
};

function Step(props: CardProps & { step: PostStepView }) {
  const chat = () => props.post.stepThread ? threadOf(props.post.stepThread, props.project.envId) : undefined;
  const take = () => {
    props.feed.hold();
    void reportAsync(takePostStep(props.project, props.post.postId, stepTexts[props.step.kind]()));
  };
  return (
    <If when={!props.post.stepped} else={
      <If when={chat()} else={<Button variant="outline" disabled label={props.step.kind === "follow" ? t("feed.stepped.follow") : t("feed.stepped.open")} labels={[t("feed.stepped.follow"), t("feed.stepped.open")]} testID="feed-stepped" />}>
        {(thread) => <Button variant="outline" label={t("feed.stepped.chat")} testID="feed-step-chat" onPress={() => showProjectChat(props.project, thread())} />}
      </If>
    }>
      <Button variant="outline" label={stepLabels[props.step.kind](props.project, props.step)} cut testID={`feed-step-${props.step.kind}`} onPress={take} />
    </If>
  );
}

const thumbLabels: Record<PostVote, { rest: () => string; on: () => string }> = {
  up: { rest: () => t("feed.useful"), on: () => t("feed.usefulUndo") },
  down: { rest: () => t("feed.useless"), on: () => t("feed.uselessUndo") },
};

function Vote(props: CardProps & { vote: PostVote }) {
  const on = () => props.post.vote === props.vote;
  return (
    <ThumbButton thumb={props.vote} on={on()} label={thumbLabels[props.vote][on() ? "on" : "rest"]()} testID={`feed-vote-${props.vote}-${props.post.postId}`}
      onPress={() => {
        props.feed.hold();
        void reportAsync(votePost(props.project, props.post.postId, on() ? null : props.vote));
      }} />
  );
}

function Lesson(props: CardProps & { lesson: NonNullable<PostView["lesson"]> }) {
  return (
    <View class="items-start">
      <Pressable shape="line" label={t("feed.openLesson")} testID={`feed-lesson-${props.post.postId}`}
        onPress={() => showProjectPage(props.project, { kind: "memory", text: props.lesson.text, shown: "learned" })}>
        <Txt size="small" tone="3">{props.lesson.told ? t("feed.lessonTold", { text: props.lesson.text }) : t("feed.lesson", { text: props.lesson.text })}</Txt>
      </Pressable>
    </View>
  );
}

function LessonLine(props: CardProps) {
  return (
    <Reveal animate open={props.post.learning || !!props.post.lesson} content={
      <Swap value={props.post.learning}>
        <If when={props.post.learning} else={<If when={props.post.lesson}>{(lesson) => <Lesson {...props} lesson={lesson()} />}</If>}>
          <View class="flex-row items-center gap-1.5" testID={`feed-learning-${props.post.postId}`}><Txt size="small" tone="4">{t("feed.learning")}</Txt></View>
        </If>
      </Swap>
    } />
  );
}

const removeAsked = (project: ThreadView, post: PostView) => confirmAndRun({
  title: t("feed.removeTitle"),
  body: t("feed.removeBody"),
  action: t("feed.remove"),
  destructive: true,
}, () => removePost(project, post.postId));

function PostMenu(props: { project: ThreadView; post: PostView }) {
  const { chat, sourced } = untracked(() => ({
    chat: props.post.threadId === props.project.threadId ? undefined : threadOf(props.post.threadId, props.project.envId),
    sourced: !!props.post.source,
  }));
  return (
    <>
      <If when={chat}>{(thread) => <MenuItem icon="chat" label={t("feed.openChat")} testID="feed-menu-open" onSelect={() => showProjectChat(props.project, thread())} />}</If>
      <If when={sourced}><MenuItem icon="bell" label={t("feed.openSource")} testID="feed-menu-source" onSelect={() => showSource(props.project, props.post)} /></If>
      <MenuItem icon="copy" label={t("feed.copyText")} testID="feed-menu-copy" onSelect={() => copyText(postText(props.post), null)} />
      <TaskMenuItem project={props.project} text={() => postText(props.post)} testID="feed-menu-task" />
      <MenuSeparator />
      <MenuItem icon="trash" destructive label={t("feed.remove")} asks testID="feed-menu-remove" onSelect={() => void removeAsked(props.project, props.post)} />
    </>
  );
}

function Head(props: CardProps & { name: string }) {
  return (
    <View class="h-5 flex-row items-center gap-1.5">
      <Txt weight="semibold" lines={1} shrink testID={`feed-from-${props.post.postId}`}>{props.name}</Txt>
      <Txt tone="4">{DOT}</Txt>
      <View class="min-w-0 flex-1 items-start"><View tooltip={<Tip label={clock(props.post.at)} placement="top" />}><Txt tone="4" tabular lines={1}>{rowAge(props.post.at)}</Txt></View></View>
      <ControlRow height={24} place="end">
        <Menu label={t("feed.more")} align="end" trigger={<MenuIconTrigger icon="more" label={t("feed.more")} testID={`feed-post-${props.post.postId}-more`} />}>
          <PostMenu project={props.project} post={props.post} />
        </Menu>
      </ControlRow>
    </View>
  );
}

export function PostCard(props: CardProps) {
  const id = () => props.post.postId;
  const pull = () => {
    const url = props.post.pullRequest;
    if (!url) return undefined;
    const chat = linkOwner(props.project, url);
    const pr = chat.pullRequests.find((link) => link.url === url);
    return pr && { chat, pr };
  };
  const outside = () => sourceOf(props.post, props.project.threadId) === "outside" ? props.post.source : undefined;
  const name = () => {
    const source = outside();
    if (source) return shortName(source.name);
    return props.post.threadId === props.project.threadId ? threadTitle(props.project) : chatTitle(props.project, props.post.threadId);
  };
  const attached = () => props.post.files.length > 0 || !!pull() || !!props.post.link || !!props.post.around;
  const start = () => {
    props.feed.hold();
    void reportAsync(replyToPost(props.project, id(), t("feed.startMessage")));
  };
  const idea = () => props.post.kind === "idea" && !props.post.answered;
  const step = () => props.post.step && (props.post.step.kind !== "tell" || threadOf(props.post.step.threadId ?? "", props.project.envId) || props.post.stepped) ? props.post.step : undefined;
  let view: ViewRef | undefined;
  const motion = createMotion();
  watch(() => projectAim(props.project) === id(), (aimed) => {
    if (!aimed) return;
    nextFrame(() => {
      reachedProjectAim();
      view?.reveal({ vertical: "center" });
      if (moving()) void motion.play(landed);
    });
  });
  const card = () => ({ project: props.project, feed: props.feed, post: props.post });
  const face = () => (
    <View ref={(target) => { view = target; }} testID={`feed-post-${id()}`} class="w-full border-b border-line-1 px-4 pb-2 pt-3.5" style={motion.style}>
      <If when={props.post.basis}>{(basis) => <BasisLine project={props.project} post={props.post} basis={basis()} />}</If>
      <View class="w-full flex-row gap-3">
        <If when={outside()} else={<Face project={props.project} threadId={props.post.threadId} />}>
          {(source) => <OutsideFace label={source().name} testID={`feed-source-${id()}`} onPress={() => showSource(props.project, props.post)} />}
        </If>
        <View class="min-w-0 flex-1">
          <Head {...card()} name={name()} />
          <Txt size="step" testID={`feed-post-${id()}-title`}>{postTitle(props.post)}</Txt>
          <If when={props.post.body}>{(body) => <Clamp limit={BODY_HEIGHT} slack={BODY_SLACK} identity={id()} testID="feed-read-on"><Txt size="step" tone="2">{plainMarkdown(body())}</Txt></Clamp>}</If>
          <If when={attached()}>
            <View class="gap-2 pt-2">
              <Each of={props.post.files} key={(file) => file.path}>{(file) => <PostFile project={props.project} post={props.post} file={file()} entry={props.feed.file(file().path)} />}</Each>
              <If when={pull()}>{(link) => <PostPull project={props.project} chat={link().chat} pr={link().pr} />}</If>
              <If when={props.post.link}>{(link) => <PostLink project={props.project} link={link()} name={props.post.source?.name ?? ""} />}</If>
              <If when={props.post.around}>{(around) => <PostAround around={around()} />}</If>
            </View>
          </If>
          <If when={step()}>{(next) => <View class="flex-row pt-2"><Step {...card()} step={next()} /></View>}</If>
          <If when={idea()}>
            <View class="flex-row pt-2"><Button variant="outline" label={t("feed.start")} testID="feed-idea-start" onPress={start} /></View>
          </If>
          <ControlRow height={28} place="messageStart" class="pt-1">
            <Vote {...card()} vote="up" />
            <Vote {...card()} vote="down" />
            <IconButton icon="chat" label={t("talk.about")} tip={{ placement: "top" }} testID={`feed-talk-${id()}`} onPress={() => talkAbout(props.project, postItem(props.project.threadId, props.post))} />
          </ControlRow>
          <LessonLine {...card()} />
        </View>
      </View>
    </View>
  );
  return <ContextMenu area trigger={face()}><PostMenu project={props.project} post={props.post} /></ContextMenu>;
}

