import { keymap, openUrl, platform, View } from "nsh";
import { t } from "nsh/i18n";
import { task, watch } from "../../../lib/reactive";
import { appearanceOptions, browserProfiles, viewportOptions, zoomLevels } from "../../../shared/browser";
import { attachToDraft, requestDraftFocus, threadDraftKey } from "../../../shared/drafts";
import { setSettingsOpen } from "../../../shared/dialogs";
import { copyText, report, reveal } from "../../../shared/feedback";
import { environmentName } from "../../../shared/names";
import { browserInspect } from "../../../store/browser";
import { agentOf, environmentOf, LOCAL, settingsIn, threadOf } from "../../../store/session";
import { composerDrafts } from "../../../store/threads";
import type { BrowserPageView, BrowserViewport } from "../../../store/types";
import { AnnotationHint } from "../../../ui/Annotation";
import { BrowserAddress } from "../../../ui/BrowserControls";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { isNarrow } from "../../../ui/layout";
import { Menu, MenuIconTrigger, MenuItem, MenuSeparator, SubMenu } from "../../../ui/Menu";
import { PanelBar } from "../../../ui/PanelBar";
import { showToast } from "../../../ui/Toast";
import { setSettingsTarget } from "../../environments/target";
import { openSetting } from "../../settings/navigation";
import { loopbackLink } from "../../thread/open";
import { BatchEdits } from "./BatchEdits";
import type { Notes } from "./picking";
import { newBrowser } from "./state";
import type { BrowserFeed, Size } from "./surface";

type Props = {
  page?: BrowserPageView;
  feed: BrowserFeed;
  notes: Notes;
  width: number;
  area: Size;
  debug: boolean;
  focused: boolean;
  toggleDebug: () => void;
};

function controls(props: Props) {
  const { feed } = props;
  const { envId, threadId } = feed.pane;
  const images = () => {
    const thread = threadOf(threadId, envId);
    return thread && agentOf(thread.agentId, envId)?.capabilities.attachments;
  };
  const capture = task(async () => {
    const target = feed.target();
    const key = threadDraftKey(feed.pane);
    if (!target || !key || !images()) return;
    const hit = await browserInspect(target, null, null, true);
    const data = hit.png;
    if (hit.error || !data) return report({ ok: false, code: hit.error });
    const attached = composerDrafts.attachData({ key, envId, allowFiles: false }, [{ name: "screenshot.png", mime: "image/png", data }]);
    attachToDraft(attached, () => requestDraftFocus(feed.pane));
  });
  const recording = task(async () => {
    const result = await feed.run({ type: "record", start: !props.page?.recording });
    const path = result?.recordingPath;
    if (!path) return;
    const revealLocal = envId === LOCAL && platform.os !== "web";
    showToast(() => t("browser.recordingSaved"), {
      detail: () => path,
      action: revealLocal ? { label: () => t("settings.env.reveal"), onPress: () => reveal(path) }
        : { label: () => t("files.copyPath"), onPress: () => copyText(path) },
    });
  });
  const resize = (viewport: BrowserViewport, zoom: number) => {
    const { width, height } = props.area;
    void feed.run({ type: "resize", viewport, width: Math.round(width), height: Math.round(height), zoom });
  };
  const zoom = (step: number) => {
    if (!props.page) return;
    const level = zoomLevels[zoomLevels.indexOf(props.page.zoom) + step];
    if (level) resize(props.page.viewport, level);
  };
  return { capture, recording, resize, zoom, images };
}

export function Toolbar(props: Props) {
  const { feed } = props;
  const { envId } = feed.pane;
  const page = () => props.page;
  const url = () => page()?.url ?? (feed.pane.tabId === null ? feed.pane.address : "");
  const settings = () => settingsIn(envId).browser;
  const level = () => page()?.zoom ?? settings().zoom;
  const viewport = () => page()?.viewport ?? settings().viewport;
  const editing = () => !!props.notes.draft().edit;
  const locationBlocked = () => !feed.canNavigate() || editing();
  const blocked = () => !feed.allow() || editing();
  const empty = () => !url();
  const external = () => !empty() && (envId === LOCAL || !loopbackLink(url()));
  const compact = () => props.width < 450 || isNarrow();
  const tiny = () => props.width < 410 || isNarrow();
  const pending = () => props.notes.draft().pending.length > 0;
  const picking = props.notes.active;
  const pickDisabled = () => empty() || blocked() || !feed.ready();
  const hint = () => {
    if (props.notes.bypass()) return t("browser.bypassHint");
    if (isNarrow()) return t("browser.touchHint");
    if (editing()) return t("browser.moreHint");
    if (props.width < 500) return t("browser.smallHint");
    return pending() || props.width < 560 ? t("browser.batchHint") : t("browser.pickHint");
  };
  const { capture, recording, resize, zoom, images } = controls(props);
  const refresh = () => {
    if (!blocked() && !empty()) void feed.run({ type: "history", action: page()?.loading ? "stop" : "reload" });
  };
  let location: (() => void) | undefined;
  watch(() => props.focused && !locationBlocked() && !props.notes.draft().picking, (active) => {
    if (active) return keymap.bind({
      "mod+l": () => location?.(),
      "mod+r": refresh,
    }, { when: "always", overFocused: true });
  });
  const viewports = () => (
    <Each of={viewportOptions()} key={(option) => option.value}>
      {(option) => <MenuItem label={option().label} description={option().detail} checkable checked={viewport() === option().value}
        testID={`browser-viewport-${option().value}`} disabled={blocked()} onSelect={() => resize(option().value, level())} />}
    </Each>
  );
  return (
    <PanelBar testID="browser-toolbar">
      <If when={picking()} else={<>
        <IconButton label={t("browser.back")} icon="arrow-left" testID="browser-back" disabled={blocked() || !page()?.canGoBack}
          onPress={() => void feed.run({ type: "history", action: "back" })} />
        <If when={!isNarrow() && props.width >= 340}>
          <IconButton label={t("browser.forward")} icon="arrow-right" testID="browser-forward" disabled={blocked() || !page()?.canGoForward}
            onPress={() => void feed.run({ type: "history", action: "forward" })} />
        </If>
        <IconButton label={page()?.loading ? t("browser.stop") : t("browser.refresh")} icon={page()?.loading ? "close" : "refresh"}
          testID="browser-refresh" disabled={blocked() || empty()} onPress={refresh} />
        <BrowserAddress url={url()} submitted={feed.address()} disabled={locationBlocked()} focus={(activate) => { location = activate; }}
          remote={envId !== LOCAL ? environmentName(environmentOf(envId), envId) : undefined}
          navigate={feed.navigate} />
      </>}>
        <View class="absolute inset-0 bg-focus/10 pointer-events-none" />
        <IconButton icon="close" tone="focus" size={24} iconSize={14} label={t("browser.done")} testID="browser-done" onPress={props.notes.toggle} />
        <AnnotationHint label={hint()} compact={compact()} />
      </If>
      <If when={page()?.recording}>
        <IconButton label={t("browser.stopRecording")} icon="stop" tone="destructive" testID="browser-end-recording"
          busy={recording.busy()} disabled={blocked()} onPress={() => void recording()} />
      </If>
      <If when={pending()} else={
        <If when={!picking()}>
          <If when={compact()} else={
            <Button size="small" label={t("browser.annotate")} icon="rename" testID="browser-annotate" disabled={pickDisabled()} onPress={props.notes.toggle} />
          }>
            <IconButton icon="rename" label={t("browser.annotate")} testID="browser-annotate" disabled={pickDisabled()} onPress={props.notes.toggle} />
          </If>
        </If>
      }>
        <BatchEdits notes={props.notes} disabled={blocked() || props.notes.busy()} />
      </If>
      <If when={!tiny() && (!pending() || picking())}>
        <View class="mx-0.5 h-4 w-px shrink-0 bg-line-2" />
        <Menu label={t("browser.devices")} align="end" width="narrow"
          trigger={<MenuIconTrigger icon="laptop" active={viewport() !== "fill"} testID="browser-viewport" />}>
          {viewports()}
        </Menu>
        <IconButton label={t("browser.tools")} icon="terminal" selected={props.debug} testID="browser-devtools" disabled={empty()} onPress={props.toggleDebug} />
      </If>
      <Menu label={t("browser.more")} align="end" trigger={<MenuIconTrigger icon="more" testID="browser-more" />}>
        <If when={page()?.owner === "available"}>
          <MenuItem label={t("browser.take")} icon="shield" disabled={blocked()} testID="browser-claim"
            onSelect={() => void feed.run({ type: "take_control" })} />
        </If>
        <MenuItem label={t("browser.externalOpen")} icon="external" disabled={!external()} testID="browser-external" onSelect={() => void openUrl(url())} />
        <MenuItem label={t("browser.copy")} icon="copy" disabled={empty()} testID="browser-copy-url" onSelect={() => copyText(url())} />
        <MenuItem label={t("browser.hardReload")} icon="refresh" disabled={blocked() || empty()} onSelect={() => void feed.run({ type: "history", action: "hard_reload" })} />
        <MenuSeparator />
        <SubMenu label={t("browser.newProfile")} icon="web" width="narrow" testID="browser-new-profile">
          <Each of={browserProfiles(settings())} key={(profile) => profile.id}>
            {(profile) => <MenuItem label={profile().name} checked={profile().id === page()?.profile} checkable
              testID={`browser-open-${profile().id}`} onSelect={() => void newBrowser(feed.pane, "", profile().id)} />}
          </Each>
        </SubMenu>
        <If when={tiny() || (pending() && !picking())}>
          <SubMenu label={t("browser.devices")} icon="laptop" testID="browser-devices-more" width="narrow">{viewports()}</SubMenu>
          <MenuItem icon="terminal" label={t("browser.tools")} testID="browser-devtools-more" disabled={empty()} onSelect={props.toggleDebug} />
        </If>
        <SubMenu label={t("browser.appearance")} width="narrow">
          <Each of={appearanceOptions()} key={(option) => option.value}>
            {(option) => <MenuItem label={option().label} checkable checked={page()?.appearance === option().value} disabled={blocked()}
              onSelect={() => void feed.run({ type: "appearance", appearance: option().value })} />}
          </Each>
        </SubMenu>
        <SubMenu label={t("browser.zoom")} value={`${level()}%`} testID="browser-zoom" width="narrow">
          <MenuItem label={t("browser.zoomIn")} disabled={blocked() || level() === zoomLevels.at(-1)} closeOnSelect={false} onSelect={() => zoom(1)} />
          <MenuItem label={t("browser.zoomOut")} disabled={blocked() || level() === zoomLevels[0]} closeOnSelect={false} onSelect={() => zoom(-1)} />
          <MenuItem label={t("browser.resetZoom")} disabled={blocked() || level() === 100} onSelect={() => resize(viewport(), 100)} />
        </SubMenu>
        <MenuSeparator />
        <MenuItem label={t("browser.capture")} disabled={!feed.ready() || !images() || empty()} testID="browser-screenshot" onSelect={() => void capture()} />
        <MenuItem label={page()?.recording ? t("browser.stopRecording") : t("browser.startRecording")} disabled={blocked() || empty() || recording.busy()}
          testID="browser-record" onSelect={() => void recording()} />
        <MenuItem label={t("browser.settings")} icon="settings" testID="browser-settings" onSelect={() => {
          setSettingsTarget(envId);
          openSetting("browser");
          setSettingsOpen(true);
        }} />
      </Menu>
    </PanelBar>
  );
}
