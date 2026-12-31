import { computed, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../../shared/failures";
import { environmentName } from "../../../shared/names";
import { activeWorkbenchPane, paneViewKey, type BrowserPane } from "../../../shared/panes";
import { mainFeed, sideFeed, type ThreadFeed } from "../../../store/feed";
import type { FailureCode, ItemView } from "../../../store/types";
import { outputLinks } from "../../thread/WebLinks";
import { loopbackLink } from "./forward";
import { environmentOf, threadKey } from "../../../store/session";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { PanelBar } from "../../../ui/PanelBar";
import { PickBorder, ProgressLine } from "../../../ui/motion";
import { Txt } from "../../../ui/Txt";
import { annotations } from "./picking";
import { Page } from "./Page";
import { watch } from "../../../lib/reactive";
import { Toolbar } from "./Toolbar";
import { paneFor } from "./state";
import { browserFeed, type BrowserFeed } from "./surface";
import { scrollbarTheme } from "../../../ui/scrollbar";

function Diagnostics(props: { feed: BrowserFeed; close: () => void }) {
  const network = signal(false);
  const tones = { error: "destructive", warning: "warning", console: "2", network: "2" } as const;
  const refresh = () => props.feed.inject("logs");
  watch(props.feed.ready, (ready) => { if (ready) refresh(); });
  const rows = computed(() => props.feed.logs().filter((line) => (line.kind === "network") === network()));
  return (
    <View class="h-41 shrink-0 border-t border-line-1" testID="browser-diagnostics">
      <PanelBar>
        <Button size="small" label={t("browser.console")} selected={!network()} testID="browser-console" onPress={() => network.set(false)} />
        <Button size="small" label={t("browser.network")} selected={network()} testID="browser-network" onPress={() => network.set(true)} />
        <View class="flex-1" />
        <IconButton label={t("browser.refresh")} icon="refresh" onPress={refresh} />
        <IconButton label={t("common.close")} icon="close" testID="browser-hide-tools" onPress={props.close} />
      </PanelBar>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-4 py-1.5">
        <If when={!rows().length}><Txt tone="3" size="small">{t("browser.noLogs")}</Txt></If>
        <Each of={rows()} key="index">
          {(line) => <View selectable class="py-0.5">
            <Txt size="code" tone={tones[line().kind]}>{line().text}</Txt>
          </View>}
        </Each>
      </Scroll>
    </View>
  );
}

export function recentServerLinks() {
  const byOutput = new WeakMap<ItemView, string[]>();
  return (feed: Pick<ThreadFeed, "rowItems" | "item">) => {
    const found = new Set<string>();
    const { ids, item: lookup } = feed.rowItems();
    for (let i = ids.length - 1; i >= Math.max(0, ids.length - 60); i--) {
      const id = ids[i];
      if (!id) continue;
      const kind = lookup(id)?.kind;
      if (kind !== "agentMsg" && kind !== "execCommand" && kind !== "sentMessage") continue;
      const item = feed.item(id);
      if (!item) continue;
      let links = byOutput.get(item);
      if (!links) {
        links = outputLinks(item.text.slice(-4096) + "\n" + item.outputHead + "\n" + item.outputTail).filter(loopbackLink);
        byOutput.set(item, links);
      }
      for (const url of links) {
        found.add(url);
        if (found.size === 4) return [...found];
      }
    }
    return [...found];
  };
}

function ServerLinks(props: { feed: BrowserFeed }) {
  const recent = recentServerLinks();
  const urls = computed(() => {
    const key = threadKey(props.feed.pane);
    const feed = [mainFeed, sideFeed].find((candidate) => {
      const thread = candidate.selection();
      return thread && threadKey(thread) === key;
    });
    return feed ? recent(feed) : [];
  });
  return (
    <If when={urls().length > 0}>
      <View class="mt-2 max-w-full items-center gap-1">
        <Each of={urls()} key={(url) => url}>
          {(url, index) => <Button label={url().replace(/^https?:\/\//, "")} size="small" icon="web" testID={`browser-server-${index()}`}
            onPress={() => props.feed.navigate(url())} />}
        </Each>
      </View>
    </If>
  );
}

export function BrowserPages(props: { pages: BrowserPane[]; covered: boolean }) {
  const width = signal(540);
  const shown = () => props.covered ? undefined : paneFor(activeWorkbenchPane())?.id;
  return (
    <View class="min-h-0 w-full flex-1" classList={{ hidden: !shown() }} onLayout={({ bounds }) => { if (shown()) width.set(bounds.size.width); }}>
      <Each of={props.pages} key={paneViewKey}>
        {(browser) => <BrowserPanel pane={browser()} width={width()} active={browser().id === shown()} />}
      </Each>
    </View>
  );
}

function BrowserPanel(props: { pane: BrowserPane; width: number; active: boolean }) {
  const feed = browserFeed(props.pane);
  const notes = annotations(feed);
  const tools = signal(false);
  const focused = signal(false);
  const machine = () => environmentName(environmentOf(feed.machine()), feed.machine());
  const reason = (code: FailureCode) => {
    if (code === "disconnected") return feed.page().file ? t("files.offline") : t("browser.offline");
    if (code === "insufficientScope") return t("browser.forwardDenied");
    if (code !== "browserFailed") return failureText(code);
    return feed.page().file ? t("files.readFailed") : t("browser.loadHint", { machine: machine() });
  };
  return (
    <View class="relative min-h-0 min-w-0 flex-1 overflow-hidden" classList={{ hidden: !props.active }} testID="browser-panel"
      onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
      <Toolbar feed={feed} focused={props.active && focused()} width={props.width} notes={notes} page={feed.page()} debug={tools()} toggleDebug={() => tools.update((value) => !value)} />
      <View class="relative min-h-0 min-w-0 flex-1 overflow-hidden">
        <Page feed={feed} notes={notes} />
        <ProgressLine active={feed.page().loading && !feed.problem()} testID="browser-progress" />
        <If when={props.active && !feed.page().url && !feed.page().file && feed.machine() === props.pane.envId}>
          <View class="absolute inset-0 items-center justify-center bg-background px-6">
            <ServerLinks feed={feed} />
          </View>
        </If>
        <If when={feed.problem()}>
          {(error) => (
            <View class="absolute inset-0 items-center justify-center gap-2 bg-background px-6" testID="browser-message">
              <Icon name="alert-circle" size={18} tone="3" />
              <If when={error() !== "disconnected"}><Txt weight="medium">{t("browser.loadFailed")}</Txt></If>
              <Txt tone="3" size="small">{reason(error())}</Txt>
              <If when={error() !== "insufficientScope" && error() !== "disconnected"}>
                <Button label={t("browser.refresh")} icon="refresh" variant="outline" onPress={feed.refresh} />
              </If>
            </View>
          )}
        </If>
      </View>
      <If when={tools()}><Diagnostics feed={feed} close={() => tools.set(false)} /></If>
      <If when={notes.active()}><PickBorder /></If>
    </View>
  );
}
