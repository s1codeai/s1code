import { keymap, openUrl, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../../lib/reactive";
import { appearanceOptions, viewportOptions, zoomLevels } from "../../../shared/browser";
import { attachToDraft, requestDraftFocus, threadDraftKey } from "../../../shared/drafts";
import { copyText, report } from "../../../shared/feedback";
import { nativeSnapshots } from "../../../store/browser";
import { composerDrafts } from "../../../store/threads";
import { environments, LOCAL } from "../../../store/session";
import type { BrowserViewport } from "../../../store/types";
import { AnnotationHint } from "../../../ui/Annotation";
import { BrowserAddress } from "../../../ui/BrowserControls";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { isNarrow } from "../../../ui/layout";
import { ChoiceItem, Menu, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../../ui/Menu";
import { PanelBar } from "../../../ui/PanelBar";
import { DownloadButton } from "../../thread/openFile";
import { openAssetPanel } from "../../../shared/panes";
import { BatchEdits } from "./BatchEdits";
import { loopbackLink, openExternal } from "./forward";
import { MachineLabel, MachineMenu } from "./MachineMenu";
import type { Notes } from "./picking";
import { browserSettings, newBrowser } from "./state";
import type { BrowserFeed, BrowserPage } from "./surface";

type Props = {
  page: BrowserPage;
  feed: BrowserFeed;
  notes: Notes;
  width: number;
  debug: boolean;
  focused: boolean;
  toggleDebug: () => void;
};

function PlaceItems(props: { feed: BrowserFeed; page: BrowserPage }) {
  const { feed } = props;
  const url = () => props.page.url;
  const file = () => props.page.file;
  const openOutside = () => {
    const address = feed.external();
    if (!file()) void openExternal(url(), { envId: feed.machine(), threadId: feed.pane.threadId });
    else if (address) void openUrl(address);
  };
  const copyPlace = () => {
    const path = file();
    copyText(path || url(), path ? "path" : "link");
  };
  return (
    <>
      <MenuItem label={t("browser.externalOpen")} icon="external" disabled={!feed.online() || !feed.external()} testID="browser-external" onSelect={openOutside} />
      <MenuItem label={file() ? t("files.copyPath") : t("browser.copy")} icon="copy" disabled={!url() && !file()} testID="browser-copy-url" onSelect={copyPlace} />
    </>
  );
}

export function Toolbar(props: Props) {
  const { feed } = props;
  const { envId } = feed.pane;
  const page = () => props.page;
  const url = () => page().url;
  const level = () => page().zoom;
  const viewport = () => page().viewport;
  const editing = () => !!props.notes.draft().edit;
  const file = () => page().file;
  const empty = () => !url() && !file();
  const mapped = () => {
    const address = feed.physical();
    return address && !file() && address !== url() ? new URL(address).host : undefined;
  };
  const note = () => {
    if (!feed.online()) return t("browser.offline");
    const address = mapped();
    return address ? t("browser.forwarded", { address }) : undefined;
  };
  const place = () => ({ machine: feed.machine(), note: note(), compact: compact() });
  const local = () => !file() && (!url() || loopbackLink(url()));
  const machine = () => {
    if (local() && (environments().length > 1 || feed.machine() !== LOCAL)) return "choice";
    return file() && feed.machine() !== LOCAL ? "label" : undefined;
  };
  const compact = () => props.width < 450 || isNarrow();
  const tiny = () => props.width < 410 || isNarrow();
  const pending = () => props.notes.draft().pending.length > 0;
  const picking = props.notes.active;
  const pickDisabled = () => empty() || editing() || !feed.ready();
  const hint = () => {
    if (props.notes.bypass()) return t("browser.bypassHint");
    if (isNarrow()) return t("browser.touchHint");
    if (editing()) return t("browser.moreHint");
    if (props.width < 500) return t("browser.smallHint");
    return pending() || props.width < 560 ? t("browser.batchHint") : t("browser.pickHint");
  };
  const resize = (viewport: BrowserViewport, zoom: number) => feed.patch({ viewport, zoom });
  const zoom = (step: number) => {
    const next = zoomLevels[zoomLevels.indexOf(level()) + step];
    if (next) resize(viewport(), next);
  };
  const capture = task(async () => {
    const key = threadDraftKey(feed.pane);
    if (!key || !props.notes.supportsImages()) return;
    const data = await feed.capture();
    if (!data) return report({ ok: false }, () => t("browser.snapshotFailed"));
    const attached = composerDrafts.attachData({ key, envId, allowFiles: false }, [{ name: "screenshot.png", mime: "image/png", data }]);
    attachToDraft(key, [attached], () => requestDraftFocus(feed.pane));
  });
  const refresh = () => { if (!editing() && !empty()) feed.refresh(); };
  let location: (() => void) | undefined;
  watch(() => props.focused && !editing() && !props.notes.draft().picking, (active) => {
    if (active) return keymap.bind({
      "mod+l": () => location?.(),
      "mod+r": refresh,
    }, { when: "always", overFocused: true });
  });
  const viewports = () => (
    <Each of={viewportOptions()} key={(option) => option.value}>
      {(option) => <ChoiceItem label={option().label} description={option().detail} checked={viewport() === option().value}
        testID={`browser-viewport-${option().value}`} disabled={editing()} onSelect={() => resize(option().value, level())} />}
    </Each>
  );
  return (
    <PanelBar testID="browser-toolbar" lead="icon" height={28}>
      <If when={picking()} else={<>
        <IconButton label={t("browser.back")} icon="arrow-left" testID="browser-back" disabled={editing() || !page().canGoBack}
          onPress={() => feed.view()?.goBack()} />
        <If when={!isNarrow() && props.width >= 340}>
          <IconButton label={t("browser.forward")} icon="arrow-right" testID="browser-forward" disabled={editing() || !page().canGoForward}
            onPress={() => feed.view()?.goForward()} />
        </If>
        <IconButton label={page().loading ? t("browser.stop") : t("browser.refresh")} icon={page().loading ? "close" : "refresh"}
          testID="browser-refresh" disabled={editing() || empty()} onPress={refresh} />
        <BrowserAddress url={url()} file={file()} disabled={editing()} focus={(activate) => { location = activate; }}
          navigate={feed.navigate} items={<PlaceItems feed={feed} page={page()} />} machine={<>
            <If when={machine() === "choice"}>
              <MachineMenu {...place()} machines={environments()} mapped={mapped()} choose={feed.switchMachine} />
            </If>
            <If when={machine() === "label"}><MachineLabel {...place()} /></If>
          </>} />
        <If when={feed.activeAsset()}>
          {(asset) => <DownloadButton subject={asset()} testID="browser-download" />}
        </If>
      </>}>
        <View class="absolute inset-0 bg-focus/10 pointer-events-none" />
        <IconButton icon="close" tone="focus" label={t("browser.done")} testID="browser-done" onPress={props.notes.toggle} />
        <AnnotationHint label={hint()} compact={compact()} />
      </If>
      <If when={pending()} else={
        <If when={!picking()}>
          <If when={compact()} else={
            <Button label={t("browser.annotate")} icon="rename" testID="browser-annotate" disabled={pickDisabled()} onPress={props.notes.toggle} />
          }>
            <IconButton icon="rename" label={t("browser.annotate")} testID="browser-annotate" disabled={pickDisabled()} onPress={props.notes.toggle} />
          </If>
        </If>
      }>
        <BatchEdits notes={props.notes} disabled={editing() || props.notes.busy()} />
      </If>
      <If when={!tiny() && (!pending() || picking())}>
        <View class="mx-0.5 h-4 w-px shrink-0 bg-line-2" />
        <Menu label={t("browser.devices")} align="end"
          trigger={<MenuIconTrigger icon="laptop" active={viewport() !== "fill"} testID="browser-viewport" />}>
          {viewports()}
        </Menu>
        <IconButton label={t("browser.tools")} icon="terminal" selected={props.debug} testID="browser-devtools" disabled={empty()} onPress={props.toggleDebug} />
      </If>
      <Menu label={t("browser.more")} align="end" trigger={<MenuIconTrigger icon="more" testID="browser-more" />}>
        <If when={feed.activeAsset()}>
          {(asset) => <MenuItem icon="file" label={t("files.showSource")} onSelect={() => openAssetPanel(asset(), true)} />}
        </If>
        <PlaceItems feed={feed} page={page()} />
        <If when={nativeSnapshots}>
          <MenuItem label={t("browser.capture")} icon="screenshot" disabled={!feed.ready() || !props.notes.supportsImages() || capture.busy() || props.notes.busy()}
            testID="browser-screenshot" onSelect={() => void capture()} />
        </If>
        <MenuSeparator />
        <If when={nativeSnapshots}>
          <MenuItem label={t("browser.hardReload")} icon="refresh" disabled={editing() || empty()}
            onSelect={() => file() ? feed.refresh() : void feed.configure(level(), page().appearance, true)} />
        </If>
        <MenuItem label={t("browser.private")} icon="web" testID="browser-open-incognito" onSelect={() => newBrowser(feed.pane, "", true)} />
        <If when={tiny() || (pending() && !picking())}>
          <SubMenu label={t("browser.devices")} icon="laptop" testID="browser-devices-more">{viewports()}</SubMenu>
          <MenuItem icon="terminal" label={t("browser.tools")} testID="browser-devtools-more" disabled={empty()} onSelect={props.toggleDebug} />
        </If>
        <SubMenu label={t("browser.appearance")} icon="appearance" value={appearanceOptions().find((option) => option.value === page().appearance)?.label}
          values={appearanceOptions().map((option) => option.label)} testID="browser-appearance">
          <Each of={appearanceOptions()} key={(option) => option.value}>
            {(option) => <ChoiceItem label={option().label} checked={page().appearance === option().value} disabled={editing()}
              onSelect={() => feed.patch({ appearance: option().value })} />}
          </Each>
        </SubMenu>
        <SubMenu label={t("browser.zoom")} icon="zoom" value={`${level()}%`} values={zoomLevels.map((zoomed) => `${zoomed}%`)} testID="browser-zoom">
          <ChoiceItem label={t("browser.zoomIn")} disabled={editing() || level() === zoomLevels.at(-1)} closeOnSelect={false} onSelect={() => zoom(1)} />
          <ChoiceItem label={t("browser.zoomOut")} disabled={editing() || level() === zoomLevels[0]} closeOnSelect={false} onSelect={() => zoom(-1)} />
          <ChoiceItem label={t("browser.resetZoom")} disabled={editing() || level() === 100} onSelect={() => resize(viewport(), 100)} />
        </SubMenu>
        <MenuSeparator />
        <MenuItem label={t("browser.settings")} icon="settings" testID="browser-settings" onSelect={() => browserSettings(envId)} />
      </Menu>
    </PanelBar>
  );
}
