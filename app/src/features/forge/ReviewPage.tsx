import { computed, keymap, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../lib/reactive";
import { searchOpen } from "../../shared/dialogs";
import { shortcuts } from "../../shared/shortcuts";
import type { ForgeEntryView, ForgeListKind, ForgeRepositoryView, ForgeTargetView } from "../../store/types";
import { IconButton } from "../../ui/IconButton";
import { isNarrow, isWide } from "../../ui/layout";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { PanelTab } from "../../ui/PanelTab";
import { Segmented } from "../../ui/Segmented";
import { Sheet } from "../../ui/Sheet";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";
import { MainTitleBar } from "../shell/Chrome";
import { leaveForgePage, openForgePage } from "../shell/navigation";
import { pullRequestIcon, pullRequestTone } from "../thread/PullRequests";
import { ForgeDetail } from "./Details";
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
  const listRevision = signal(0);
  const detailRevision = signal(0);
  const repositories = signal<ForgeRepositoryView[] | null>(null);
  const requestLink = signal<{ url: string; title?: string } | null>(null);
  const selected = computed(() => tabs().entries.find((entry) => reviewEntryKey(entry) === tabs().selected));
  const visible = () => collapsed() ? undefined : selected();
  const expanded = () => maximized() && !!visible();
  const visibleEntries = computed(() => {
    const entry = visible();
    return entry ? [entry] : [];
  });

  function pick(entry: ReviewEntry) {
    const id = reviewEntryKey(entry);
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
  }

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

  function follow(url: string, title?: string, context?: ForgeTargetView) {
    const target = pullRequestTarget(url, context) ?? listedTarget(url);
    if (target) {
      requestLink.set(null);
      pick({ kind: "pullRequests", target, url, title });
      return true;
    }
    if (!repositories()) {
      requestLink.set({ url, title });
      return true;
    }
    showToast(() => t("forge.notFound"), { tone: "error" });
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
    if (target) pick({ kind: "pullRequests", target, ...pending });
    else showToast(() => t("forge.notFound"), { tone: "error" });
  }

  watch(requestedPullRequest, (link) => {
    if (!link) return;
    requestedPullRequest.set(null);
    if (link.guideTarget) {
      pick({ kind: "pullRequests", target: link.guideTarget, url: link.url });
      maximized.set(true);
    } else follow(link.url);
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
  keymap.bind(shortcuts.close, () => {
    if (!cancelReviewConfirmation() && !searchOpen()) leaveForgePage();
  }, { when: "always" });

  const detail = () => (
    <View class="min-h-0 min-w-0 flex-1">
      <View class="shrink-0 flex-row items-center border-b border-line-1">
        <Scroll horizontal class="min-w-0 flex-1" contentClass="flex-row items-center gap-1 px-2 py-1">
          <Each of={tabs().entries} key={reviewEntryKey}>
            {(entry) => {
              const id = () => reviewEntryKey(entry());
              const index = () => tabs().entries.findIndex((item) => reviewEntryKey(item) === id());
              const row = () => {
                const live = entry().row;
                return live ? overlayRow(live, Date.now()) : live;
              };
              const state = () => row()?.pullRequestState;
              const isPR = () => entry().kind === "pullRequests";
              return (
                <ContextMenu trigger={<PanelTab testID={`review-tab-${entry().kind}-${entry().target.number}`}
                  label={t("pr.number", { number: entry().target.number })}
                  icon={isPR() ? pullRequestIcon({ state: state() }) : "info"}
                  iconTone={isPR() ? pullRequestTone({ state: state(), isDraft: row()?.draft ?? false }) : undefined}
                  selected={id() === tabs().selected} closeLabel={t("common.close")} tooltip={entry().url}
                  onPress={() => pick(entry())} onClose={() => close(id(), "one")} />}>
                  <MenuItem label={t("workbench.close")} onSelect={() => close(id(), "one")} />
                  <MenuItem label={t("workbench.closeOthers")} disabled={tabs().entries.length < 2} onSelect={() => close(id(), "others")} />
                  <MenuItem label={t("workbench.closeRight")} disabled={index() === tabs().entries.length - 1} onSelect={() => close(id(), "right")} />
                  <MenuItem label={t("workbench.closeAll")} onSelect={() => tabs.set(emptyTabs)} />
                  <MenuItem label={t("forge.moveTabLeft")} disabled={index() === 0} onSelect={() => move(id(), -1)} />
                  <MenuItem label={t("forge.moveTabRight")} disabled={index() === tabs().entries.length - 1} onSelect={() => move(id(), 1)} />
                </ContextMenu>
              );
            }}
          </Each>
        </Scroll>
        <IconButton icon={maximized() ? "minimize" : "maximize"} testID="forge-detail-maximize"
          label={maximized() ? t("workbench.restore") : t("workbench.maximize")}
          onPress={() => maximized.update((value) => !value)} />
        <IconButton icon="close" label={t("common.close")} testID="forge-detail-close" onPress={closeSelected} />
      </View>
      <Each of={visibleEntries()} key={reviewEntryKey}>
        {(entry) => <ForgeDetail entry={entry()} revision={detailRevision()} onMaximize={() => maximized.set(true)} onPullRequestLink={follow} onChanged={() => listRevision.update((value) => value + 1)} />}
      </Each>
    </View>
  );

  return (
    <View class="relative h-full min-w-0 flex-1 bg-background" testID="review-page">
      <MainTitleBar>
        <IconButton icon="arrow-left" label={t("chrome.back")} onPress={leaveForgePage} testID="forge-back" />
        <If when={!isNarrow()}><Txt weight="semibold">{t("nav.review")}</Txt></If>
        <Segmented<ForgeListKind> label={t("nav.review")} value={props.kind}
          options={[
            { value: "pullRequests", label: listTitle.pullRequests(), icon: "pull-request", testID: "review-pull-requests" },
            { value: "issues", label: listTitle.issues(), icon: "info", testID: "review-issues" },
          ]}
          onChange={openForgePage} />
        <View class="flex-1" />
        <If when={selected()}>
          <IconButton icon={collapsed() ? "workbench" : "workbench-on"} testID="forge-toggle-detail"
            label={collapsed() ? t("workbench.show") : t("workbench.hide")} selected={!collapsed()}
            tip={{ shortcut: shortcuts.workbench }} onPress={toggle} />
        </If>
      </MainTitleBar>
      <View class="min-h-0 min-w-0 flex-1 flex-row">
        <View class="min-h-0 min-w-0 flex-1" classList={{ hidden: expanded() }}>
          <Each of={[props.kind]} key={(kind) => kind}>
            {(kind) => <ForgeListPage kind={kind()} selected={selected()} onSelect={pick} onPullRequestLink={follow}
              revision={listRevision()} onSpeedAction={() => detailRevision.update((value) => value + 1)} onRepositories={receiveRepositories} onRows={(rows) => updateRows(kind(), rows)} />}
          </Each>
        </View>
        <If when={(isWide() || expanded()) && visible()} else={
          <If when={isWide() || expanded() ? undefined : visible()}>
            {(entry) => <Sheet open label={entry().title ?? entry().url} onOpenChange={(open) => { if (!open) collapsed.set(true); }}>
              <View class="h-[500px] min-h-0">{detail()}</View>
            </Sheet>}
          </If>
        }>
          <View class="h-full min-w-0" classList={{
            "flex-1": expanded(),
            "w-[48%] min-w-[320px] max-w-[720px] shrink-0 border-l border-line-1": !expanded(),
          }}>{detail()}</View>
        </If>
      </View>
    </View>
  );
}
