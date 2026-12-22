import { computed, keymap, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { searchOpen } from "../../shared/dialogs";
import { shortcuts } from "../../shared/shortcuts";
import type { ForgeEntryView, ForgeRepositoryView, ForgeTargetView, ReviewScope } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { isWide } from "../../ui/layout";
import { PageTabs } from "../../ui/PageTabs";
import { ResizeSplit } from "../../ui/ResizeSplit";
import { NoticeHost } from "../../ui/TopNotice";
import { MainTitleBar } from "../shell/Chrome";
import { leaveForgePage, openForgePage } from "../shell/navigation";
import { openExternal } from "../workbench/browser/forward";
import { cancelReviewConfirmation } from "./confirmation";
import { DetailChrome } from "./DetailLayout";
import { ForgeDetail } from "./Details";
import { reviewScopes, scopeTitle } from "./preferences";
import { ReviewList } from "./ReviewList";
import { openedReview, repositoryOf, requestedReview, reviewEntryKey, reviewReference, reviewTarget, type ReviewEntry } from "./targets";

const barHeight = 44;
const tabIDs: Record<ReviewScope, string> = { all: "review-all", pullRequests: "review-pull-requests", issues: "review-issues" };

type Link = { url: string; title?: string; context?: ForgeTargetView; external: boolean };

export function ReviewPage(props: { scope: ReviewScope }) {
  const maximized = signal(false);
  const listWidth = signal(340);
  const listRevision = signal(0);
  const detailRevision = signal(0);
  const first = signal<ReviewEntry | undefined>(undefined);
  const repositories = signal<ForgeRepositoryView[] | null>(null);
  const waiting = signal<Link | null>(null);
  const opened = () => openedReview()?.entry;
  const fits = (entry: ReviewEntry) => props.scope === "all" || props.scope === entry.kind;
  const expanded = () => maximized() && opened() !== undefined;
  const listShown = () => isWide() ? !expanded() : !opened();
  const detailShown = () => isWide() || opened() !== undefined;

  const show = (entry: ReviewEntry, followed: boolean) => {
    waiting.set(null);
    openedReview.set({ entry, followed });
  };
  const showList = () => {
    if (isWide()) maximized.set(false);
    else openedReview.set(null);
  };
  const chooseScope = (scope: ReviewScope) => {
    if (scope === props.scope) return;
    const entry = opened();
    if (entry && scope !== "all" && scope !== entry.kind) {
      first.set(undefined);
      openedReview.set(null);
    }
    openForgePage(scope);
  };
  watch(() => {
    const entry = first();
    return isWide() && !opened() && !waiting() && entry && fits(entry) ? entry : undefined;
  }, (entry) => { if (entry) show(entry, false); });

  const resolve = (link: Link): ReviewEntry | undefined => {
    const known = reviewTarget(link.url, link.context);
    if (known) return { ...known, url: link.url, title: link.title };
    const found = reviewReference(link.url);
    const listed = found && repositories()?.find((item) => repositoryOf({ host: item.host, repository: item.name }) === repositoryOf(found.reference));
    return found && listed ? { kind: found.kind, target: { ...found.reference, envId: listed.envId, projectId: listed.projectId }, url: link.url, title: link.title } : undefined;
  };
  const follow = (link: Link, followed: boolean): boolean => {
    const entry = resolve(link);
    if (entry) {
      show(entry, followed);
      return true;
    }
    if (!repositories()) {
      waiting.set(link);
      return true;
    }
    if (link.external) void openExternal(link.url);
    return false;
  };
  const receiveRepositories = (next: ForgeRepositoryView[]) => {
    repositories.set(next);
    const link = waiting();
    waiting.set(null);
    if (link) follow(link, false);
  };
  const updateRows = (rows: ForgeEntryView[]) => {
    const current = openedReview();
    const row = current && rows.find((row) => row.url.toLowerCase() === current.entry.url.toLowerCase());
    if (current && row && row !== current.entry.row) openedReview.set({ ...current, entry: { ...current.entry, title: row.title, row } });
  };
  watch(requestedReview, (link) => {
    if (!link) return;
    requestedReview.set(null);
    if (link.guideTarget) {
      show({ kind: "pullRequests", target: link.guideTarget, url: link.url }, false);
      maximized.set(true);
    } else follow({ url: link.url, external: true }, opened() !== undefined);
  });

  const free = (run: () => void) => () => { if (!searchOpen()) run(); };
  const maximize = () => { if (isWide() && opened()) maximized.update((value) => !value); };
  const stepOut = () => {
    if (!listShown()) showList();
    else leaveForgePage();
  };
  keymap.bind(shortcuts.maximize, free(maximize));
  keymap.bind(shortcuts.closePane, free(stepOut));
  keymap.bind(shortcuts.close, () => {
    if (!cancelReviewConfirmation() && !searchOpen()) stepOut();
  }, { when: "always" });

  const list = () => <View class="min-h-0 min-w-0 flex-1">
    <MainTitleBar height={barHeight} right={!isWide()}>
      <PageTabs<ReviewScope> label={t("nav.review")} value={props.scope} onChange={chooseScope}
        options={reviewScopes.map((value) => ({ value, label: scopeTitle[value](), testID: tabIDs[value] }))} />
    </MainTitleBar>
    <ReviewList scope={props.scope} selected={opened()} revision={listRevision()} onSelect={(entry) => show(entry, false)} onScope={chooseScope}
      onFirst={first.set} onRepositories={receiveRepositories} onRows={updateRows} onSpeedAction={() => detailRevision.update((value) => value + 1)}
      onLink={(url) => follow({ url, external: false }, false)} />
  </View>;
  const shown = computed(() => {
    const entry = opened();
    return entry ? [entry] : [];
  });
  const detail = () => <DetailChrome.Provider value={{
    bar: (content) => <MainTitleBar height={barHeight} left={!listShown()} right>
      <If when={!listShown()}>
        <IconButton icon="arrow-left" label={t("review.showList")} tip={{ shortcut: isWide() ? shortcuts.maximize : shortcuts.close }} testID="review-back" onPress={showList} />
      </If>
      {content}
    </MainTitleBar>,
    get led() { return !listShown(); },
    get hideList() { return isWide() && listShown() ? maximize : undefined; },
  }}>
    <View class="min-h-0 min-w-0 flex-1">
      <Each of={shown()} key={reviewEntryKey}>
        {(entry) => <ForgeDetail entry={entry()} revision={detailRevision()} onChanged={() => listRevision.update((value) => value + 1)}
          onPullRequestLink={(url, title, context) => follow({ url, title, context, external: true }, true)} />}
      </Each>
      <If when={!opened()}><MainTitleBar height={barHeight} left={!listShown()} right /></If>
    </View>
  </DetailChrome.Provider>;

  return <View class="relative h-full min-w-0 flex-1 bg-background" testID="review-page">
    <NoticeHost />
    <ResizeSplit label={t("forge.resizeDetail")}
      first={{ body: list, size: () => detailShown() ? listWidth() : undefined, min: 284, visible: listShown, onResize: (size) => { if (isWide() && listShown()) listWidth.set(size); } }}
      second={{ body: detail, min: 315, visible: detailShown }} />
  </View>;
}
