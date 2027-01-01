import { View } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../i18n/format";
import { chooseFilter, projectFilter, type FeedFilter } from "../../shared/projectPanel";
import type { ThreadView } from "../../store/types";
import { workstreamBook } from "../../store/workstreams";
import { Button } from "../../ui/Button";
import { corner } from "../../ui/control";
import { Icon } from "../../ui/Icon";
import { PageTabs } from "../../ui/PageTabs";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";
import type { FeedRow } from "./feed";
import { createFeed, type FeedState } from "./feedState";
import { NearContext, nearScroll } from "../../lib/near";
import { Empty, Filtered, PaneBar, PaneInset, PaneScroll, Waiting } from "./parts";
import { PostCard } from "./PostCard";
import { showProjectPage } from "./viewer";

const filterLabels: Record<FeedFilter, () => string> = {
  all: () => t("feed.filter.all"),
  results: () => t("feed.filter.results"),
  findings: () => t("feed.filter.findings"),
  outside: () => t("feed.filter.outside"),
};
const filters: FeedFilter[] = ["all", "results", "findings", "outside"];

const emptyTexts: Record<FeedFilter, { title: () => string; text: () => string }> = {
  all: { title: () => t("feed.empty"), text: () => t("feed.emptyHint") },
  results: { title: () => t("feed.empty.results"), text: () => t("feed.emptyHint.results") },
  findings: { title: () => t("feed.empty.findings"), text: () => t("feed.emptyHint.findings") },
  outside: { title: () => t("feed.empty.outside"), text: () => t("feed.emptyHint.outside") },
};

const postOf = (row: FeedRow) => (row.kind === "post" ? row.post : undefined);

function Seen() {
  return <View class="items-center border-b border-line-1 py-2" testID="feed-seen"><Txt size="small" tone="4">{t("feed.seenHere")}</Txt></View>;
}

function PostSkeletons(props: { count: number; testID: string }) {
  return (
    <Skeleton label={t("workstream.loading")} testID={props.testID}>
      <Each of={Array.from({ length: props.count }, (_, index) => index)} key={(index) => index}>
        {() => (
          <View class="w-full flex-row gap-3 border-b border-line-1 px-4 pb-3 pt-3.5">
            <SkeletonBar class="size-8" fill="soft" />
            <View class="min-w-0 flex-1 gap-2.5 pt-1">
              <SkeletonBar class="h-2.5 w-30" />
              <SkeletonBar class="h-2.5 w-full" fill="soft" />
              <SkeletonBar class="h-2.5 w-2/3" fill="soft" />
            </View>
          </View>
        )}
      </Each>
    </Skeleton>
  );
}

function NewPosts(props: { feed: FeedState }) {
  const inset = PaneInset();
  return (
    <If when={props.feed.hidden() > 0}>
      <View class="absolute left-0 right-0 z-20 items-center pointer-events-box-none" style={{ top: inset() + 10 }}>
        <Pressable shape="context" label={tn("feed.newPosts", props.feed.hidden())} testID="feed-new" onPress={props.feed.showNew}>
          <View class={`h-7.5 flex-row items-center gap-1 bg-ink pl-2.5 pr-3 shadow-md ${corner.round}`}>
            <Icon name="arrow-up" size={14} tone="on-ink" />
            <Txt size="small" weight="medium" tone="on-ink">{tn("feed.newPosts", props.feed.hidden())}</Txt>
          </View>
        </Pressable>
      </View>
    </If>
  );
}

export function ProjectFeed(props: { project: ThreadView }) {
  const book = workstreamBook(() => props.project);
  const feed = createFeed(() => props.project, book);
  const near = nearScroll();
  const filter = () => projectFilter(props.project, "feed");
  const head = () => (
    <PaneBar actions={<Button icon="bell" quiet="3" label={t("watch.title")} testID="feed-watch" onPress={() => showProjectPage(props.project, { kind: "watch" })} />}>
      <PageTabs variant="bar" label={t("workstream.tab.feed")} value={filter()} options={filters.map((value) => ({ value, label: filterLabels[value](), testID: `feed-filter-${value}` }))}
        onChange={(next) => chooseFilter(props.project, "feed", next)} />
    </PaneBar>
  );
  return (
    <NearContext.Provider value={near.step}>
      <PaneScroll project={props.project} testID="project-feed" scrollRef={feed.ref} head={head()} over={<NewPosts feed={feed} />}
        onScroll={(event) => { feed.scrolled(event); near.scrolled(event.offset.y); }}>
        <Waiting loaded={book().feedLoaded} error={book().error} skeleton={() => <PostSkeletons count={4} testID="feed-loading" />}>
          <Filtered value={filter()} order={filters} class="flex-1 pb-12">
            {(shown) => (
              <If when={feed.rows().length > 0} else={<Empty title={emptyTexts[shown].title()} text={emptyTexts[shown].text()} testID="feed-empty" />}>
                <Each of={feed.rows()} key={(row) => row.key}>
                  {(row) => <If when={postOf(row())} else={<Seen />}>{(post) => <PostCard project={props.project} feed={feed} post={post()} />}</If>}
                </Each>
                <If when={feed.readingOlder()}><PostSkeletons count={2} testID="feed-older-loading" /></If>
              </If>
            )}
          </Filtered>
        </Waiting>
      </PaneScroll>
    </NearContext.Provider>
  );
}
