import { cleanup, computed, keymap, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { searchOpen } from "../../shared/dialogs";
import { shortcuts } from "../../shared/shortcuts";
import type { ForgeEntryView, ForgeListKind, ForgeRepositoryView, ForgeTargetView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { isWide } from "../../ui/layout";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { PanelTab } from "../../ui/PanelTab";
import { PageTabs } from "../../ui/PageTabs";
import { ResizeSplit } from "../../ui/ResizeSplit";
import { TabStrip } from "../../ui/TabStrip";
import { TitleBar } from "../../ui/TitleBar";
import { Sheet } from "../../ui/Sheet";

import { MainTitleBar } from "../shell/Chrome";
import { NoticeHost } from "../../ui/TopNotice";
import { openExternal } from "../workbench/browser/forward";
import { leaveForgePage, openForgePage } from "../shell/navigation";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { ForgeDetail } from "./Details";
import { issueStatus } from "./IssueStatus";
import { ForgeListPage } from "./ForgeListPage";
import { overlayRow } from "./listState";
import { listTitle } from "./preferences";
import { cancelReviewConfirmation } from "./confirmation";
import { pullRequestFromUrl, pullRequestTarget, requestedPullRequest, reviewEntryKey, type ReviewEntry } from "./targets";

type Tabs = { entries: ReviewEntry[]; selected: string | null };
const emptyTabs: Tabs = { entries: [], selected: null };

export function ReviewPage(props: { kind: ForgeListKind }) {
  const tabs = signal<Tabs>(emptyTabs);
  const collapsed = signal(false);
  const maximized = signal(false);
  const listWidth = signal(386);
  const remembered: Partial<Record<ForgeListKind, string>> = {};
  const listRevision = signal(0);
  const detailRevision = signal(0);
  const repositories = signal<ForgeRepositoryView[] | null>(null);
  const requestLink = signal<{ url: string; title?: string; external: boolean } | null>(null);
  const selected = computed(() => tabs().entries.find((entry) => reviewEntryKey(entry) === tabs().selected));
  const visible = () => collapsed() ? undefined : selected();
  const expanded = () => maximized() && !!visible();
  const visibleEntries = computed(() => {
    const entry = visible();
    return entry ? [entry] : [];
  });

  function pick(entry: ReviewEntry) {
    const id = reviewEntryKey(entry);
    remembered[entry.kind] = id;
    tabs.update(({ entries }) => ({
      entries: entries.some((item) => reviewEntryKey(item) === id)
        ? entries.map((item) => reviewEntryKey(item) === id ? { ...item, ...entry, row: entry.row ?? item.row } : item)
        : [...entries, entry],
      selected: id,
    }));
    collapsed.set(false);
  }

  function close(id: string, scope: "one" | "others" | "right") {
    tabs.update(({ entries, selected }) => {
      const index = entries.findIndex((entry) => reviewEntryKey(entry) === id);
      if (index < 0) return { entries, selected };
      const kept = {
        one: () => entries.filter((entry) => reviewEntryKey(entry) !== id),
        others: () => entries.slice(index, index + 1),
        right: () => entries.slice(0, index + 1),
      }[scope]();
      const neighbor = kept[Math.min(index, kept.length - 1)];
      if (kept.some((entry) => reviewEntryKey(entry) === selected)) return { entries: kept, selected };
      return { entries: kept, selected: neighbor ? reviewEntryKey(neighbor) : null };
    });
    if (!selected()) maximized.set(false);
  }

  function chooseKind(kind: ForgeListKind) {
    if (kind === props.kind) return;
    openForgePage(kind);
  }

  watch(() => props.kind, (kind) => {
    const id = remembered[kind];
    if (id && tabs().entries.some((entry) => reviewEntryKey(entry) === id)) {
      tabs.update((value) => ({ ...value, selected: id }));
    }
  });

  function move(id: string, direction: -1 | 1) {
    tabs.update(({ entries, selected }) => {
      const index = entries.findIndex((entry) => reviewEntryKey(entry) === id);
      const entry = entries[index];
      const nextIndex = index + direction;
      if (!entry || nextIndex < 0 || nextIndex >= entries.length) return { entries, selected };
      const ordered = entries.filter((item) => item !== entry);
      ordered.splice(nextIndex, 0, entry);
      return { entries: ordered, selected };
    });
  }

  function listedTarget(url: string) {
    const reference = pullRequestFromUrl(url);
    if (!reference) return;
    const repository = repositories()?.find((item) => item.host.toLowerCase() === reference.host.toLowerCase()
      && item.name.toLowerCase() === reference.repository.toLowerCase());
    if (repository) return { ...reference, envId: repository.envId, projectId: repository.projectId };
  }

  function follow(url: string, title?: string, context?: ForgeTargetView, external = false) {
    const target = pullRequestTarget(url, context) ?? listedTarget(url);
    if (target) {
      requestLink.set(null);
      pick({ kind: "pullRequests", target, url, title });
      return true;
    }
    if (!repositories()) {
      requestLink.set({ url, title, external });
      return true;
    }
    if (external) void openExternal(url);
    return false;
  }

  function updateRows(kind: ForgeListKind, rows: ForgeEntryView[]) {
    if (!tabs().entries.length) return;
    const updated = new Map(rows.map((row) => [reviewEntryKey({ kind, target: row.target, url: row.url }), row]));
    tabs.update(({ entries, selected }) => ({
      selected,
      entries: entries.map((entry) => {
        const row = updated.get(reviewEntryKey(entry));
        return row ? { ...entry, title: row.title, row } : entry;
      }),
    }));
  }

  function receiveRepositories(next: ForgeRepositoryView[]) {
    repositories.set(next);
    const pending = requestLink();
    if (!pending) return;
    requestLink.set(null);
    const target = pullRequestTarget(pending.url) ?? listedTarget(pending.url);
    if (target) pick({ kind: "pullRequests", target, url: pending.url, title: pending.title });
    else if (pending.external) void openExternal(pending.url);
  }

  watch(requestedPullRequest, (link) => {
    if (!link) return;
    requestedPullRequest.set(null);
    if (link.guideTarget) {
      pick({ kind: "pullRequests", target: link.guideTarget, url: link.url });
      maximized.set(true);
    } else follow(link.url, undefined, undefined, true);
  });

  const toggle = () => {
    if (selected() && !searchOpen()) collapsed.update((value) => !value);
  };
  const closeSelected = () => {
    const entry = visible();
    if (entry && !searchOpen()) close(reviewEntryKey(entry), "one");
  };
  keymap.bind(shortcuts.workbench, toggle);
  keymap.bind(shortcuts.closePane, closeSelected);
  const maximize = () => { if (visible() && !searchOpen()) maximized.update((value) => !value); };
  keymap.bind(shortcuts.maximize, maximize);
  keymap.bind(shortcuts.close, () => {
    if (!cancelReviewConfirmation() && !searchOpen()) leaveForgePage();
  }, { when: "always" });

  const panelToggle = () => <IconButton icon={visible() ? "workbench-on" : "workbench"} testID="forge-toggle-detail"
    label={visible() ? t("workbench.hide") : t("workbench.show")} checked={!!visible()}
    tip={{ shortcut: shortcuts.workbench }} onPress={toggle} />;
  const headerHeight = 52;
  const detailControls = () => <>
    <TabStrip selected={tabs().selected}>{(tabRef) =>
      <Each of={tabs().entries} key={reviewEntryKey}>
        {(entry) => {
          const id = () => reviewEntryKey(entry());
          const tabId = id();
          cleanup(() => tabRef(tabId));
          const index = () => tabs().entries.findIndex((item) => reviewEntryKey(item) === id());
          const row = () => {
            const live = entry().row;
            return live ? overlayRow(live, Date.now()) : live;
          };
          const state = () => row()?.pullRequestState;
          const isPR = () => entry().kind === "pullRequests";
          const issue = () => issueStatus(row()?.issueState);
          return (
            <ContextMenu trigger={<PanelTab testID={`review-tab-${entry().kind}-${entry().target.number}`}
              label={t("pr.number", { number: entry().target.number })}
              buttonRef={(view) => tabRef(id(), view)}
              icon={isPR() ? pullRequestIcon({ state: state() }) : issue().icon}
              iconTone={isPR() ? pullRequestTone({ state: state(), isDraft: row()?.draft ?? false }) : issue().tone}
              selected={id() === tabs().selected} closeLabel={t("common.close")} tooltip={entry().url}
              onPress={() => pick(entry())} onClose={() => close(id(), "one")} />}>
              <MenuItem label={t("workbench.close")} onSelect={() => close(id(), "one")} />
              <MenuItem label={t("workbench.closeOthers")} disabled={tabs().entries.length < 2} onSelect={() => close(id(), "others")} />
              <MenuItem label={t("workbench.closeRight")} disabled={index() === tabs().entries.length - 1} onSelect={() => close(id(), "right")} />
              <MenuItem label={t("workbench.closeAll")} onSelect={() => { tabs.set(emptyTabs); maximized.set(false); }} />
              <MenuItem label={t("forge.moveTabLeft")} disabled={index() === 0} onSelect={() => move(id(), -1)} />
              <MenuItem label={t("forge.moveTabRight")} disabled={index() === tabs().entries.length - 1} onSelect={() => move(id(), 1)} />
            </ContextMenu>
          );
        }}
      </Each>}
    </TabStrip>
    <IconButton icon={maximized() ? "minimize" : "maximize"} testID="forge-detail-maximize"
      label={maximized() ? t("workbench.restore") : t("workbench.maximize")}
      checked={expanded()} tip={{ shortcut: shortcuts.maximize }} onPress={maximize} />
    {panelToggle()}
  </>;
  const detail = (sheet = false) => (
    <View class="min-h-0 min-w-0 flex-1">
      <If when={expanded()} else={<TitleBar height={headerHeight} left={false} right={!sheet}>{detailControls()}</TitleBar>}>
        <MainTitleBar height={headerHeight} right>{detailControls()}</MainTitleBar>
      </If>
      <Each of={visibleEntries()} key={reviewEntryKey}>
        {(entry) => <ForgeDetail entry={entry()} revision={detailRevision()} onPullRequestLink={follow} onChanged={() => listRevision.update((value) => value + 1)} />}
      </Each>
    </View>
  );

  const list = () => <View class="min-h-0 min-w-0 flex-1">
    <MainTitleBar height={headerHeight} right={!isWide() || !visible()}>
      <PageTabs<ForgeListKind> label={t("nav.review")} value={props.kind}
        options={[
          { value: "pullRequests", label: listTitle.pullRequests(), icon: "pull-request", testID: "review-pull-requests" },
          { value: "issues", label: listTitle.issues(), icon: "info", testID: "review-issues" },
        ]} onChange={chooseKind} />
      <View class="min-w-0 flex-1" />
      <If when={selected() && !visible()}>{panelToggle()}</If>
    </MainTitleBar>
    <Each of={[props.kind]} key={(kind) => kind}>
      {(kind) => <ForgeListPage kind={kind()} selected={selected()} onSelect={pick} onPullRequestLink={follow}
        revision={listRevision()} onSpeedAction={() => detailRevision.update((value) => value + 1)}
        onRepositories={receiveRepositories} onRows={(rows) => updateRows(kind(), rows)} />}
    </Each>
  </View>;

  return <View class="relative h-full min-w-0 flex-1 bg-background" testID="review-page">
    <NoticeHost />
    <If when={isWide() || expanded()} else={
      <>
        {list()}
        <If when={visible()}>
          {(entry) => <Sheet open label={entry().title ?? entry().url} onOpenChange={(open) => { if (!open) collapsed.set(true); }}>
            <View class="h-[500px] min-h-0">{detail(true)}</View>
          </Sheet>}
        </If>
      </>
    }>
      <ResizeSplit label={t("forge.resizeDetail")}
        first={{ body: list, size: () => visible() ? listWidth() : undefined, min: 235, visible: () => !expanded(), onResize: listWidth.set }}
        second={{ body: () => <If when={visible()}>{detail()}</If>, min: 315, visible: () => !!visible() }} />
    </If>
  </View>;
}
