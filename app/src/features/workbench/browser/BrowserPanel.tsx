import { computed, resource, Scroll, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { failureText } from "../../../shared/failures";
import { environmentName } from "../../../shared/names";
import type { BrowserPane } from "../../../shared/panes";
import { browserLogs } from "../../../store/browser";
import { mainFeed, sideFeed } from "../../../store/feed";
import { outputLinks } from "../../thread/WebLinks";
import { loopbackLink } from "../../thread/open";
import { environmentOf, threadKey } from "../../../store/session";
import type { BrowserPageView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { Dialog } from "../../../ui/Dialog";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { PanelBar } from "../../../ui/PanelBar";
import { PickBorder, Spinner } from "../../../ui/motion";
import { Txt } from "../../../ui/Txt";
import { TextField } from "../../../ui/TextField";
import { annotations, type Notes } from "./picking";
import { Screen } from "./Screen";
import { Toolbar } from "./Toolbar";
import { browserFeed, type BrowserFeed, type Size } from "./surface";
import { newBrowser } from "./state";
import { scrollbarTheme } from "../../../ui/scrollbar";

function Diagnostics(props: { page: BrowserPageView; feed: BrowserFeed; close: () => void }) {
  const network = signal(false);
  const tones = { error: "destructive", warning: "warning", console: "2", network: "2" } as const;
  const refresh = signal(0);
  const read = resource(() => props.feed.online() ? `${props.page.document}/${props.page.loading}/${refresh()}` : null,
    () => browserLogs(props.feed.pane, props.page.tabId));
  const rows = computed(() => read()?.lines.filter((line) => (line.kind === "network") === network()) ?? []);
  return (
    <View class="h-[164px] shrink-0 border-t border-line-1" testID="browser-diagnostics">
      <PanelBar>
        <Button size="small" label={t("browser.console")} selected={!network()} testID="browser-console" onPress={() => network.set(false)} />
        <Button size="small" label={t("browser.network")} selected={network()} testID="browser-network" onPress={() => network.set(true)} />
        <View class="flex-1" />
        <IconButton label={t("browser.refresh")} icon="refresh" busy={read.loading()} onPress={() => refresh.update((n) => n + 1)} />
        <IconButton label={t("common.close")} icon="close" testID="browser-hide-tools" onPress={props.close} />
      </PanelBar>
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-3 py-1.5">
        <If when={read()?.error}>{(code) => <Txt tone="warning" size="small">{failureText(code())}</Txt>}</If>
        <If when={!read.loading() && !rows().length && !read()?.error}><Txt size="small" tone="3">{t("browser.noLogs")}</Txt></If>
        <Each of={rows()} key="index">
          {(line) => <View selectable class="py-0.5">
            <Txt size="code" tone={tones[line().kind]}>{line().text}</Txt>
          </View>}
        </Each>
      </Scroll>
    </View>
  );
}

function BrowserStatus(props: { page: BrowserPageView; feed: BrowserFeed; notes: Notes }) {
  const agent = () => props.page.owner === "agent";
  const viewer = () => props.page.owner === "viewer";
  const picking = () => props.notes.draft().picking && props.feed.allow();
  const show = () => !props.feed.online() || props.page.owner !== "available" || props.page.viewport !== "fill" || props.page.zoom !== 100;
  const indicator = () => agent() ? "agent" : "laptop";
  const label = () => {
    if (!props.feed.online()) return t("browser.offline");
    if (agent()) return t("browser.agent");
    if (viewer()) return t("browser.viewer");
    if (props.page.owner === "you") return t("browser.you");
    return `${props.page.width} × ${props.page.height}  ·  ${props.page.zoom}%`;
  };
  return (
    <If when={show()}>
      <View testID="browser-status" class="min-h-9 shrink-0 flex-row items-center gap-2 border-b border-line-1 bg-surface-1 px-3 py-1">
        <Icon name={indicator()} tone="3" size={14} />
        <Txt grow lines={1} tone={props.feed.online() ? "2" : "warning"} size="small">{label()}</Txt>
        <If when={props.feed.online()}>
          <If when={agent()}>
            <Button label={t("browser.take")} variant="solid" size="small" testID="browser-take" onPress={() => void props.feed.run({ type: "take_control" })} />
          </If>
          <If when={!picking() && props.page.owner === "you"}>
            <Button label={t("browser.release")} variant="outline" size="small" testID="browser-release" onPress={() => void props.feed.run({ type: "release" })} />
          </If>
          <If when={!picking() && props.page.owner === "available" && props.page.viewport !== "fill"}>
            <Button label={t("browser.fit")} size="small" testID="browser-fit" onPress={() => void props.feed.run({ type: "resize", viewport: "fill",
              width: props.page.width, height: props.page.height, zoom: props.page.zoom })} />
          </If>
        </If>
      </View>
    </If>
  );
}

function ServerLinks(props: { feed: BrowserFeed }) {
  const urls = computed(() => {
    const key = threadKey(props.feed.pane);
    const feed = [mainFeed, sideFeed].find((candidate) => {
      const thread = candidate.selection();
      return thread && threadKey(thread) === key;
    });
    if (!feed) return [];
    const found = new Set<string>();
    for (const id of feed.itemIds().slice(-60).reverse()) {
      const item = feed.item(id);
      if (!item || (item.kind !== "agentMsg" && item.kind !== "execCommand" && item.kind !== "sentMessage")) continue;
      for (const url of outputLinks(item.text.slice(-4096) + "\n" + item.outputHead + "\n" + item.outputTail)) {
        if (loopbackLink(url)) found.add(url);
        if (found.size === 4) return [...found];
      }
    }
    return [...found];
  });
  return (
    <If when={urls().length > 0}>
      <View class="mt-2 max-w-full items-center gap-1">
        <Txt size="small" tone="3">{t("browser.fromChat")}</Txt>
        <Each of={urls()} key={(url) => url}>
          {(url, index) => <Button label={url().replace(/^https?:\/\//, "")} size="small" icon="web" testID={`browser-server-${index()}`}
            disabled={!props.feed.allow()} onPress={() => void props.feed.run({ type: "navigate", address: url() })} />}
        </Each>
      </View>
    </If>
  );
}

function PageDialog(props: { page: BrowserPageView; feed: BrowserFeed }) {
  const response = signal<string | null>(null);
  const value = () => response() ?? props.page.prompt ?? "";
  const send = (accept: boolean) => {
    const text = accept && props.page.prompt != null ? value() : undefined;
    void props.feed.run({ type: "dialog", accept, text });
    response.set(null);
  };
  return (
    <Dialog open={props.page.dialog != null && props.feed.allow()} title={t("browser.alert")} size="small" dismissLabel={t("common.cancel")}
      onOpenChange={(open) => { if (!open) send(false); }} onSubmit={() => send(true)}
      actions={<Button variant="solid" testID="browser-alert-accept" label={t("browser.accept")} onPress={() => send(true)} />}>
      <Txt>{props.page.dialog ?? ""}</Txt>
      <If when={props.page.prompt != null}>
        <TextField autoFocus width="full" testID="browser-prompt" label={t("browser.alert")} placeholder={t("browser.reply")} value={value()} onEdit={response.set} />
      </If>
    </Dialog>
  );
}

export function BrowserPanel(props: { pane: BrowserPane; width: number }) {
  const feed = browserFeed(props.pane);
  const notes = annotations(feed);
  const tools = signal(false);
  const focused = signal(false);
  const area = signal<Size>({ width: 0, height: 0 });
  const machine = () => environmentName(environmentOf(props.pane.envId), props.pane.envId);
  return (
    <View class="relative min-h-0 min-w-0 flex-1 overflow-hidden" testID="browser-panel"
      onFocusIn={() => focused.set(true)} onFocusOut={() => focused.set(false)}>
      <If when={feed.page()} else={<View class="flex-1 items-center justify-center"><Spinner label={t("browser.restoring")} /></View>}>
        {(page) => (
          <>
            <Toolbar feed={feed} focused={focused()} width={props.width} notes={notes} page={page()} area={area()} debug={tools()} toggleDebug={() => tools.update((value) => !value)} />
            <BrowserStatus feed={feed} notes={notes} page={page()} />
            <View class="relative min-h-0 min-w-0 flex-1 overflow-hidden">
              <Screen feed={feed} notes={notes} page={page()} area={area} setArea={area.set} />
              <If when={page().owner === "viewer"}>
                <View class="absolute inset-0 items-center justify-center gap-2 bg-background">
                  <Icon name="shield" size={18} tone="3" />
                  <Txt tone="3">{t("browser.viewer")}</Txt>
                </View>
              </If>
              <If when={page().owner !== "viewer" && (!page().url || !!page().failure)}>
                <View class="absolute inset-0 items-center justify-center gap-2 bg-background px-6" testID="browser-message">
                  <Icon name={page().failure ? "alert-circle" : "web"} size={18} tone="3" />
                  <Txt weight="medium">{page().failure ? t("browser.loadFailed") : t("browser.newTitle")}</Txt>
                  <Txt tone="3" size="small">{page().failure ? t("browser.loadHint", { machine: machine() }) : t("browser.newHint")}</Txt>
                  <If when={!page().failure}><ServerLinks feed={feed} /></If>
                  <If when={page().failure}>
                    {(reason) => (
                      <>
                        <Txt size="code" tone="3" lines={1}>{reason()}</Txt>
                        <Button label={t("browser.refresh")} icon="refresh" variant="outline" disabled={!feed.allow()}
                          onPress={() => void feed.run({ type: "navigate", address: page().url })} />
                      </>
                    )}
                  </If>
                </View>
              </If>
              <If when={page().loading && page().url}>
                <View class="absolute left-0 right-0 top-0 h-0.5 bg-focus/40" style={{ pointerEvents: "none" }} />
              </If>
            </View>
            <If when={tools() && page().owner !== "viewer"}><Diagnostics page={page()} feed={feed} close={() => tools.set(false)} /></If>
            <PageDialog feed={feed} page={page()} />
            <If when={notes.active()}><PickBorder /></If>
          </>
        )}
      </If>
      <If when={feed.issue()}>
        {(error) => (
          <View class="absolute inset-0 items-center justify-center gap-3 bg-background p-5" testID="browser-error">
            <Txt tone="3">{failureText(error())}</Txt>
            <Button label={t("browser.reopen")} variant="outline" icon="plus" disabled={!feed.online()} onPress={() => void newBrowser(props.pane)} />
          </View>
        )}
      </If>
    </View>
  );
}
