import { Scroll, untracked, View, type JSX } from "nsh";
import { copyText } from "../../shared/feedback";
import { openBrowserPane, workbenchPanes } from "../../shared/panes";
import { nativeBrowser } from "../../store/browser";
import { control, corner } from "../../ui/control";
import type { MessageLinks } from "../../ui/MessageLinks";
import { ThreadScopeContext } from "./scope";
import { Button } from "../../ui/Button";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { inlineAddressWidth } from "../../ui/layout";
import { focusRing, linkCursor, referenceHover } from "../../ui/styles";
import { LOCAL, threadOf } from "../../store/session";
import { browserBlocked, browserLabel, paneFor, openRecentBrowser } from "../workbench/browser/state";
import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { webAddresses } from "./links";
import { stripAnsi } from "./ToolDetail";
import { externalWebLink, openWebLink } from "./open";
import { externalAllowed, loopbackLink, openExternal } from "../workbench/browser/forward";
import type { ThreadRef } from "../../store/types";

export function outputLinks(text: string): string[] {
  if (!text.includes(":")) return [];
  const plain = stripAnsi(text, true);
  const urls = new Set<string>();
  for (const match of webAddresses(plain)) {
    const address = externalWebLink(match);
    if (address) urls.add(address);
    if (urls.size === 8) break;
  }
  return [...urls];
}

export function BrowserReference(props: { tabId: string; onOpen?: () => void }) {
  const scope = ThreadScopeContext();
  const pane = () => {
    const ref = scope.selection();
    if (!ref) return;
    const tab = paneFor(workbenchPanes().find((item) => item.kind === "browser" && item.tabId === props.tabId) ?? null);
    return tab?.envId === ref.envId && tab.threadId === ref.threadId ? tab : null;
  };
  return (
    <If when={pane()}>
      {(tab) => <View class="max-w-full items-start">
        <Button testID="browser-reference" label={browserLabel(tab())} icon="web" size="small" variant="outline"
          onPress={() => { openBrowserPane(tab()); props.onOpen?.(); }} />
      </View>}
    </If>
  );
}

const bare = (address: string) => address.replace(/^https?:\/\//i, "").replace(/\/$/, "");

export function webLinks(thread?: ThreadRef | null, size: "body" | "small" = "body"): MessageLinks {
  const forwarded = (href: string) => !!thread && thread.envId !== LOCAL && loopbackLink(href);
  return {
    address: (url, label) => {
      const href = externalWebLink(url);
      return href && (bare(label) === bare(url) || forwarded(href)) ? href : undefined;
    },
    render: (url, label) => <InlineWebLink thread={thread ?? undefined} label={label} url={url} size={size} />,
    items: () => [
      ...(opensPanel(thread ?? undefined) ? [{ id: "panel", label: t("browser.openPanel"), linkSchemes: webSchemes }] : []),
      { id: "external", label: t("browser.externalOpen"), linkSchemes: webSchemes },
      { id: "copyLink", label: t("browser.copy") },
    ],
    choose: (id, url) => {
      if (id === "panel" && thread) openRecentBrowser(thread, url);
      if (id === "external") void openExternal(url, thread ?? undefined);
    },
  };
}

const webSchemes = ["http", "https"];
const opensPanel = (thread?: ThreadRef) =>
  nativeBrowser && !!thread && !browserBlocked(thread) && !threadOf(thread.threadId, thread.envId)?.archived;

export function WebLinkItems(props: { thread?: ThreadRef; url: string; onOpen?: () => void }) {
  const { panel, external } = untracked(() => ({
    panel: opensPanel(props.thread) ? props.thread : undefined,
    external: !props.thread || externalAllowed(props.thread, props.url),
  }));
  return (
    <>
      <If when={panel}>
        {(ref) => <MenuItem icon="workbench" label={t("browser.openPanel")} testID="link-open-panel" onSelect={() => { props.onOpen?.(); openRecentBrowser(ref(), props.url); }} />}
      </If>
      <If when={external}>
        <MenuItem icon="external" label={t("browser.externalOpen")} testID="link-open-external" onSelect={() => { props.onOpen?.(); void openExternal(props.url, props.thread); }} />
      </If>
      <MenuItem icon="copy" label={t("browser.copy")} testID="link-copy" onSelect={() => copyText(props.url, "link")} />
    </>
  );
}

function WebLinkMenu(props: { thread?: ThreadRef; url: string; children: JSX.Element }) {
  return <ContextMenu trigger={props.children}><WebLinkItems thread={props.thread} url={props.url} /></ContextMenu>;
}

function InlineWebLink(props: { thread?: ThreadRef; url: string; label: string; size: "body" | "small" }) {
  return (
    <WebLinkMenu thread={props.thread} url={props.url}>
      <View testID="web-link" role="link" focusable copyText={props.label} accessibilityLabel={props.label}
        class={`${inlineAddressWidth} min-w-0 flex-row items-center gap-0.5 px-px ${corner.glyph} ${linkCursor} ${referenceHover} ${focusRing}`}
        tooltip={<Tip label={props.url} placement="top" />}
        onPress={(event) => openWebLink(props.url, event?.modifiers, props.thread && threadOf(props.thread.threadId, props.thread.envId))}>
        <Icon name="web" size={14} tone="reference" />
        <Txt size={props.size === "small" ? "small" : "level"} tone="reference" lines={1} middle shrink inFlow>{props.label}</Txt>
      </View>
    </WebLinkMenu>
  );
}

export function WebLink(props: { thread: ThreadRef; url: string; title?: string; testID?: string }) {
  return (
    <WebLinkMenu thread={props.thread} url={props.url}>
      <View testID={props.testID} role="button" focusable accessibilityLabel={props.title ?? t("browser.openUrl", { url: props.url })}
        class={`min-w-0 ${linkCursor} flex-row items-center gap-1.5 ${referenceHover} ${focusRing}`}
        classList={{ [`max-w-70 px-2 ${control[28].height} ${control[28].corner}`]: !props.title, [`max-w-full shrink ${corner.glyph}`]: !!props.title }}
        onPress={(event) => {
          const context = threadOf(props.thread.threadId, props.thread.envId);
          if (context) openWebLink(props.url, event?.modifiers, context);
        }}>
        <If when={!props.title}><Icon name="web" size={14} tone="3" /></If>
        <Txt size={props.title ? "step" : "small"} tone="reference" lines={props.title ? undefined : 1} shrink>
          {props.title ?? props.url.replace(/^https?:\/\//, "")}
        </Txt>
        <If when={props.title}><Icon name="external" size={14} tone="reference" /></If>
      </View>
    </WebLinkMenu>
  );
}

export function WebLinks(props: { urls: string[]; thread: ThreadRef; prefix: string }) {
  return (
    <If when={props.urls.length > 0}>
      <Scroll horizontal class="h-8 w-full shrink-0" contentClass="items-center gap-1" scrollbar={false}>
        <Each of={props.urls} key={(url) => url}>
          {(url, index) => (
            <WebLink thread={props.thread} url={url()} testID={`${props.prefix}-url-${index()}`} />
          )}
        </Each>
      </Scroll>
    </If>
  );
}
