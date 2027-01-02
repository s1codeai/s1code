import { Image, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { formatClock, joinList } from "../../i18n/format";
import { nearView } from "../../lib/near";
import { bridged } from "../../lib/reactive";
import { DiffCounts } from "../../shared/DiffCounts";
import { fileKey, sourceResource } from "../../store/assets";
import type { CardKind, CardRowView, CardView, PostFileView, PostView, PullRequestPanelView, PullRequestView, SurroundingsView, ThreadView, WorkstreamFileView } from "../../store/types";
import { supportsPostSources } from "../../store/workstreams";
import { GitHubLogo } from "../../ui/AgentLogo";
import { corner } from "../../ui/control";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import type { IconName } from "../../ui/icons";
import { PageShown } from "../../ui/KeptPages";
import { ContextMenu } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { itemFrame, projectFrame, type Tone } from "../../ui/styles";
import { LineMark, Txt } from "../../ui/Txt";
import { LinkMenu, pullThing } from "../forge/LinkItems";
import { failingCheck } from "../forge/handoff";
import { checksHeadline } from "../forge/PullRequestContent";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { WebLinkItems } from "../thread/WebLinks";
import { compactNumber } from "../usage/usage";
import { checksStateLabel, pullRequestFocus } from "../workbench/pullRequestStatus";
import type { PullStep } from "../workbench/pullStep";
import { FileMenuItems } from "./FileActions";
import { pictureKind } from "./files";
import { siteOf } from "./feed";
import type { FeedState } from "./feedState";
import { shownName, Shot } from "./ItemCard";
import { markOpened, openPostLink } from "./postLink";
import { projectFile, showInProject, showProjectPull } from "./viewer";

const DOT = "·";
const tinted = { red: "border border-project-red/30 bg-project-red/10", yellow: "border border-project-yellow/30 bg-project-yellow/10" };
const room = "w-full px-4 py-3.5";

export type Pull = { chat: ThreadView; pr: PullRequestView; step: PullStep };

function Frame(props: { label: string; testID: string; tint?: keyof typeof tinted; opensUrl?: boolean; onPress?: () => void; children: JSX.Element }) {
  const look = () => {
    if (props.tint) return `${corner.bubble} ${tinted[props.tint]}`;
    return props.onPress ? itemFrame : projectFrame;
  };
  return (
    <View class={`w-full overflow-hidden ${look()}`}>
      <If when={props.onPress} else={<View testID={props.testID}>{props.children}</View>}>
        {(press) => <Pressable shape="item" label={props.label} testID={props.testID} opensUrl={props.opensUrl} onPress={press()}>{props.children}</Pressable>}
      </If>
    </View>
  );
}

function PullLine(props: { pull: Pull; class?: string }) {
  const pr = () => props.pull.step.current();
  return (
    <View class={`w-full flex-row items-center gap-1.5 ${props.class ?? ""}`}>
      <Icon name={pullRequestIcon(pr())} tone={pullRequestTone(pr())} />
      <Txt tone={pullRequestTone(pr())} lines={1} shrink testID="feed-pr-state">{pullRequestFocus(pr()).label}</Txt>
      <Txt tone="4">{DOT}</Txt>
      <Txt tone="3" tabular grow>{t("pr.number", { number: props.pull.pr.number })}</Txt>
      <If when={pr().additions != null && pr().deletions != null}><DiffCounts added={pr().additions ?? 0} removed={pr().deletions ?? 0} /></If>
    </View>
  );
}

const MOST_BARS = 24;
type Checks = PullRequestPanelView["checks"];

function CheckBars(props: { checks: Checks }) {
  const look = (check: Checks[number]) => {
    if (failingCheck(check)) return "bg-project-red";
    return check.status === "success" ? "bg-success" : "bg-surface-4";
  };
  const bars = () => {
    const looks = props.checks.filter((check) => check.status !== "skipped").map(look);
    if (looks.length <= MOST_BARS) return looks.map((fill) => ({ fill, grow: 1 }));
    return [...new Set(looks)].map((fill) => ({ fill, grow: looks.filter((other) => other === fill).length }));
  };
  return (
    <View class="w-full flex-row gap-0.5" accessibilityElementsHidden testID="feed-pr-checks">
      <Each of={bars()}>{(bar) => <View class={`h-1 rounded-full ${bar().fill}`} style={{ flexGrow: bar().grow, flexBasis: 0 }} />}</Each>
    </View>
  );
}

const pullTitle = ({ pr }: Pull) => pr.title ?? t("pr.number", { number: pr.number });

export function PullCard(props: { project: ThreadView; pull: Pull }) {
  const open = () => showProjectPull(props.project, props.pull.chat, props.pull.pr);
  const panel = () => props.pull.step.panel();
  const words = () => {
    const shown = panel();
    if (shown) return checksHeadline(shown.checks);
    const state = props.pull.pr.checksState;
    return state ? checksStateLabel[state]() : t("pr.noChecks");
  };
  const card = () => (
    <Frame label={pullTitle(props.pull)} testID={`feed-pr-${props.pull.pr.number}`} onPress={open}>
      <View class={room}>
        <PullLine pull={props.pull} />
        <View class="pt-2"><Txt size="level" weight="semibold" lines={3}>{pullTitle(props.pull)}</Txt></View>
        <View class="gap-1.5 pt-3">
          <CheckBars checks={panel()?.checks ?? []} />
          <Txt size="small" tone="3" lines={1}>{words()}</Txt>
        </View>
      </View>
    </Frame>
  );
  return <LinkMenu thing={pullThing(props.pull.pr)} thread={props.pull.chat} open={open} trigger={card()} />;
}

const pill = `h-6.5 flex-row items-center bg-black/60 px-2.5 ${corner.round}`;

export function MediaCard(props: { project: ThreadView; feed: FeedState; post: PostView; pull?: Pull }) {
  const files = () => props.post.files;
  const drawn = (file: PostFileView) => !file.missing && pictureKind(file.path) !== undefined;
  const main = () => files().find(drawn) ?? files()[0];
  const entry = (file: PostFileView): WorkstreamFileView | undefined => props.feed.file(file.path);
  const open = () => {
    const first = main();
    if (!first) return;
    const subject = (file: PostFileView) => projectFile(props.project, file.file);
    const gallery = [first, ...files().filter((file) => file !== first && !file.missing)].map(subject);
    showInProject(props.project, { kind: "file", subject: subject(first), gallery, chatId: props.post.threadId });
  };
  const count = () => <Txt size="small" tone={kindOf() ? "on-material" : "3"} tabular testID="feed-file-count">{t("feed.files", { count: files().length })}</Txt>;
  const kindOf = () => {
    const file = main();
    return file && drawn(file) ? pictureKind(file.path) : undefined;
  };
  const shots = () => {
    const file = main();
    const shape = kindOf();
    const at = file && entry(file)?.modifiedAt;
    return file && shape ? [{ shape, at, subject: projectFile(props.project, file.file, at) }] : [];
  };
  const face = (file: PostFileView) => (
    <Pressable shape="item" label={shownName(file.path)} disabled={file.missing} testID={`feed-file-${file.path}`} onPress={open}>
      <If when={kindOf()} else={
        <View class="h-11 w-full flex-row items-center gap-2 px-3.5">
          <FileIcon path={file.path} size={16} />
          <Txt lines={1} grow>{shownName(file.path)}</Txt>
          <If when={!file.missing} else={<Txt size="small" tone="3">{t("feed.fileGone")}</Txt>}><If when={files().length > 1}>{count()}</If></If>
        </View>
      }>
        <View class="relative aspect-video w-full overflow-hidden bg-surface-1">
          <Each of={shots()} key={({ at, subject }) => `${fileKey(subject)}\n${at ?? ""}`}>{(shot) => <Shot shape={shot().shape} subject={shot().subject} fill />}</Each>
          <If when={kindOf() === "video"}><View class={`absolute bottom-2.5 left-2.5 ${pill}`}><Icon name="play" size={14} tone="on-material" /></View></If>
          <If when={files().length > 1}><View class={`absolute bottom-2.5 right-2.5 ${pill}`}>{count()}</View></If>
        </View>
      </If>
    </Pressable>
  );
  return (
    <View class={`w-full overflow-hidden ${itemFrame}`}>
      <Each of={[main()].filter((file) => file !== undefined)} key={(file) => file.path}>
        {(file) => (
          <If when={entry(file())} else={face(file())}>
            {(kept) => <ContextMenu trigger={<View class="w-full">{face(file())}</View>}><FileMenuItems project={props.project} file={kept()} /></ContextMenu>}
          </If>
        )}
      </Each>
      <If when={props.pull}>
        {(pull) => (
          <LinkMenu thing={pullThing(pull().pr)} thread={pull().chat} open={() => showProjectPull(props.project, pull().chat, pull().pr)} trigger={
            <Pressable shape="band" label={pullTitle(pull())} testID={`feed-pr-${pull().pr.number}`} onPress={() => showProjectPull(props.project, pull().chat, pull().pr)}>
              <PullLine pull={pull()} class="h-10 border-t border-line-1 px-3.5" />
            </Pressable>
          } />
        )}
      </If>
    </View>
  );
}

type CardProps = { project: ThreadView; post: PostView; card: CardView };

function LinkCard(props: CardProps & { testID: string; label: string; children: JSX.Element }) {
  const url = () => props.card.url ?? "";
  return (
    <ContextMenu trigger={
      <View class="w-full"><Frame label={props.label} testID={props.testID} opensUrl onPress={() => openPostLink(props.project, props.post, url())}>{props.children}</Frame></View>
    }>
      <WebLinkItems thread={props.project} url={url()} onOpen={() => markOpened(props.project, props.post)} />
    </ContextMenu>
  );
}

function PageCard(props: CardProps) {
  const { near, ref, onLayout } = nearView();
  const shown = PageShown();
  const supported = () => supportsPostSources(props.project.envId);
  const source = bridged(() => near() && supported() && props.card.url
    ? { kind: "source" as const, envId: props.project.envId, threadId: props.project.threadId, url: props.card.url } : null, () => !shown());
  const picture = sourceResource(source, "cover");
  const pictured = () => supported() && picture.value() !== null;
  return (
    <LinkCard {...props} testID="feed-page" label={props.card.title ?? ""}>
      <View ref={ref} onLayout={onLayout} class="w-full">
        <If when={pictured()}>
          <View class="aspect-[191/100] w-full border-b border-line-1 bg-surface-1">
            <If when={picture.value()}>{(asset) => <Image testID="feed-page-picture" src={asset().url} accessibilityLabel={props.card.title ?? ""} class="h-full w-full object-cover" />}</If>
          </View>
        </If>
        <View class="h-10 w-full flex-row items-center gap-2 px-3.5">
          <Txt lines={1} grow>{props.card.title}</Txt>
          <Txt size="small" tone="3" lines={1}>{siteOf(props.card.url ?? "")}</Txt>
          <Icon name="external" size={14} tone="3" />
        </View>
      </View>
    </LinkCard>
  );
}

function Point(props: { mark: JSX.Element; text: string }) {
  return (
    <View class="w-full flex-row gap-2">
      <View class="h-4.5 w-3.5 shrink-0 items-center justify-center">{props.mark}</View>
      <View class="min-w-0 flex-1"><Txt tone="2">{props.text}</Txt></View>
    </View>
  );
}

function ReleaseCard(props: CardProps) {
  const packages = () => props.card.rows.filter((row) => row.value);
  const points = () => props.card.rows.filter((row) => !row.value);
  return (
    <LinkCard {...props} testID="feed-release" label={`${props.card.title} ${props.card.value}`}>
      <View class={room}>
        <View class="flex-row items-center gap-1.5">
          <Icon name="tag" size={14} tone="3" />
          <Txt size="small" tone="3" lines={1} grow>{props.card.title}</Txt>
          <If when={props.card.at}>{(at) => <Txt size="small" tone="3" tabular>{formatClock(at(), "24h")}</Txt>}</If>
        </View>
        <View class="pt-1.5"><Txt size="stat" weight="semibold" lines={1}>{props.card.value}</Txt></View>
        <If when={packages().length > 0}>
          <View class="pt-2">
            <Each of={packages()} key={(row) => row.label}>
              {(row) => (
                <View class="h-7.5 flex-row items-center gap-3 border-t border-line-1">
                  <Txt size="code" tone="2" lines={1} grow>{row().label}</Txt>
                  <Txt size="small" weight="semibold" tabular>{row().value}</Txt>
                </View>
              )}
            </Each>
          </View>
        </If>
        <If when={points().length > 0}>
          <View class="gap-1.5 pt-2"><Each of={points()} key={(row) => row.label}>{(row) => <Point mark={<Icon name="check" size={14} tone="3" />} text={row().label} />}</Each></View>
        </If>
      </View>
    </LinkCard>
  );
}

const languageDots: Record<string, string> = {
  C: "bg-fg-4", "C++": "bg-project-pink", Go: "bg-project-cyan", Java: "bg-project-orange", JavaScript: "bg-project-yellow", Kotlin: "bg-project-purple",
  Python: "bg-project-blue", Ruby: "bg-project-red", Rust: "bg-project-orange", Swift: "bg-project-orange", TypeScript: "bg-project-blue", Zig: "bg-project-yellow",
};

function Stat(props: { mark: JSX.Element; text: string }) {
  return <View class="flex-row items-center gap-1.5">{props.mark}<Txt size="small" tone="3" tabular>{props.text}</Txt></View>;
}

function RepositoryCard(props: CardProps) {
  const name = () => props.card.title ?? "";
  const owner = () => name().split("/").slice(0, -1).join("/");
  return (
    <LinkCard {...props} testID="feed-repository" label={name()}>
      <View class={room}>
        <View class="flex-row items-center gap-3">
          <View class="min-w-0 flex-1">
            <If when={owner()}><Txt size="small" tone="3" lines={1}>{owner()}</Txt></If>
            <Txt size="level" weight="semibold" lines={1}>{name().split("/").at(-1)}</Txt>
          </View>
          <GitHubLogo size={18} />
        </View>
        <View class="pt-2"><Txt tone="2">{props.card.text}</Txt></View>
        <View class="flex-row flex-wrap items-center gap-x-4 gap-y-1 pt-3">
          <If when={props.card.language}>{(language) => <Stat mark={<View class={`size-2 rounded-full ${languageDots[language()] ?? "bg-fg-4"}`} />} text={language()} />}</If>
          <If when={props.card.stars != null}><Stat mark={<Icon name="favorite" size={14} tone="3" />} text={compactNumber(props.card.stars ?? 0)} /></If>
          <If when={props.card.license}>{(license) => <Txt size="small" tone="3">{license()}</Txt>}</If>
        </View>
      </View>
    </LinkCard>
  );
}

function Bars(props: { rows: CardRowView[]; fill: (index: number) => string }) {
  const most = () => Math.max(...props.rows.map((row) => row.amount ?? 0), Number.MIN_VALUE);
  const last = (index: number) => index === props.rows.length - 1;
  return (
    <View class="w-full flex-row gap-3" testID="feed-bars">
      <View class="max-w-[40%] shrink-0 gap-2">
        <Each of={props.rows} key={(row) => row.label}>{(row) => <View class="h-4.5 justify-center"><Txt size="small" tone="2" lines={1}>{row().label}</Txt></View>}</Each>
      </View>
      <View class="min-w-0 flex-1 gap-2">
        <Each of={props.rows} key={(row) => row.label}>
          {(row, index) => <View class="h-4.5 justify-center"><View class={`h-2.5 ${corner.glyph} ${props.fill(index())}`} style={{ width: `${(100 * (row().amount ?? 0)) / most()}%` }} /></View>}
        </Each>
      </View>
      <View class="shrink-0 items-end gap-2">
        <Each of={props.rows} key={(row) => row.label}>
          {(row, index) => <View class="h-4.5 justify-center"><Txt size="small" weight="semibold" tone={last(index()) || !row().value ? "1" : "3"} tabular>{row().value ?? compactNumber(row().amount ?? 0)}</Txt></View>}
        </Each>
      </View>
    </View>
  );
}

function DiscussionCard(props: CardProps) {
  return (
    <LinkCard {...props} testID="feed-discussion" label={props.card.title ?? ""}>
      <View class={room}>
        <Txt size="level" weight="semibold">{props.card.title}</Txt>
        <If when={props.card.rows.length > 0}><View class="pt-3"><Bars rows={props.card.rows} fill={() => "bg-project-orange"} /></View></If>
        <View class="flex-row items-center gap-4 pt-3">
          <If when={props.card.votes != null}><Stat mark={<Icon name="arrow-up" size={14} tone="3" />} text={compactNumber(props.card.votes ?? 0)} /></If>
          <If when={props.card.comments != null}><Stat mark={<Icon name="chat" size={14} tone="3" />} text={compactNumber(props.card.comments ?? 0)} /></If>
        </View>
      </View>
    </LinkCard>
  );
}

function FailureCard(props: CardProps) {
  const last = (index: number) => index === props.card.rows.length - 1;
  const url = () => props.post.url;
  return (
    <Frame tint="red" label={props.card.title ?? ""} testID="feed-failure" opensUrl={!!url()} onPress={url() ? () => openPostLink(props.project, props.post, url() ?? "") : undefined}>
      <View class={room}>
        <Txt size="level" weight="semibold">{props.card.title}</Txt>
        <If when={props.card.rows.length > 0}>
          <View class="pt-2.5">
            <Each of={props.card.rows}>
              {(row, index) => (
                <View class="w-full flex-row gap-3">
                  <View class="w-2 shrink-0 items-center">
                    <LineMark><View class={`size-2 rounded-full ${row().good ? "bg-success" : "bg-project-red"}`} /></LineMark>
                    <If when={!last(index())}><View class="w-px flex-1 bg-project-red/40" /></If>
                  </View>
                  <View class="min-w-0 flex-1 flex-row gap-2" classList={{ "pb-2.5": !last(index()) }}>
                    <If when={row().value}><Txt tone="3" tabular>{row().value}</Txt></If>
                    <View class="min-w-0 flex-1"><Txt tone={row().good ? "3" : "1"}>{row().label}</Txt></View>
                  </View>
                </View>
              )}
            </Each>
          </View>
        </If>
      </View>
    </Frame>
  );
}

function NumberCard(props: CardProps) {
  const last = (index: number) => index === props.card.rows.length - 1;
  return (
    <Frame label={`${props.card.value} ${props.card.text}`} testID="feed-number">
      <View class={room}>
        <View class="flex-row flex-wrap items-baseline gap-x-2.5">
          <Txt size="stat" weight="semibold" tabular>{props.card.value}</Txt>
          <Txt size="small" tone="3" shrink>{props.card.text}</Txt>
        </View>
        <If when={props.card.rows.length > 0}><View class="pt-3"><Bars rows={props.card.rows} fill={(index) => (last(index) ? "bg-project-blue" : "bg-fg-4")} /></View></If>
      </View>
    </Frame>
  );
}

function IdeaCard(props: CardProps) {
  return (
    <Frame tint="yellow" label={t("feed.idea")} testID="feed-idea">
      <View class={`gap-1.5 ${room}`}>
        <Txt size="small" tone="3">{t("feed.idea")}</Txt>
        <Each of={props.card.rows} key={(row) => row.label}>{(row) => <Point mark={<View class="size-3.5 rounded-full border border-fg-4" />} text={row().label} />}</Each>
      </View>
    </Frame>
  );
}

type Sum = { icon: IconName; tone: Tone; label: () => string; count: (day: NonNullable<CardView["day"]>) => number };
const sums: Sum[] = [
  { icon: "check-circle", tone: "success", label: () => t("feed.day.done"), count: (day) => day.done },
  { icon: "pending", tone: "warning", label: () => t("feed.day.waiting"), count: (day) => day.waiting },
  { icon: "refresh", tone: "focus", label: () => t("feed.day.working"), count: (day) => day.working },
];

function Rows(props: { children: JSX.Element }) {
  return <View class="w-full py-1">{props.children}</View>;
}

function DayCard(props: CardProps) {
  return (
    <Frame label={t("watch.daily")} testID="feed-day">
      <Rows>
        <If when={props.card.day}>
          {(day) => (
            <Each of={sums}>
              {(sum, index) => (
                <View class="h-9.5 flex-row items-center gap-2.5 px-4" classList={{ "border-t border-line-1": index() > 0 }}>
                  <Icon name={sum().icon} tone={sum().tone} />
                  <Txt grow>{sum().label()}</Txt>
                  <Txt weight="semibold" tabular>{String(sum().count(day()))}</Txt>
                </View>
              )}
            </Each>
          )}
        </If>
      </Rows>
    </Frame>
  );
}

export function AroundCard(props: { around: SurroundingsView }) {
  const rows = () => [
    { label: t("watch.named"), text: joinList(props.around.named) },
    { label: t("watch.found"), text: joinList(props.around.found) },
    { label: t("watch.upstream"), text: props.around.waits ? String(props.around.waits) : "" },
  ].filter((row) => row.text);
  return (
    <Frame label={t("feed.basis.lookAround")} testID="feed-around">
      <Rows>
        <Each of={rows()} key={(row) => row.label}>
          {(row, index) => (
            <View class="min-h-9.5 flex-row gap-3 px-4 py-2.5" classList={{ "border-t border-line-1": index() > 0 }}>
              <View class="w-16 shrink-0"><Txt tone="3">{row().label}</Txt></View>
              <View class="min-w-0 flex-1"><Txt tone="2">{row().text}</Txt></View>
            </View>
          )}
        </Each>
      </Rows>
    </Frame>
  );
}

const cards: Record<CardKind, (props: CardProps) => JSX.Element> = {
  page: PageCard,
  release: ReleaseCard,
  repository: RepositoryCard,
  discussion: DiscussionCard,
  failure: FailureCard,
  number: NumberCard,
  idea: IdeaCard,
  day: DayCard,
};

export function KindCard(props: CardProps) {
  return <Each of={[props.card.kind]}>{(kind) => cards[kind()](props)}</Each>;
}
