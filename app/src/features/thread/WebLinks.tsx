import { Scroll, View } from "nsh";
import { copyText } from "../../shared/feedback";
import { openBrowserPane, workbenchPanes } from "../../shared/panes";
import { nativeBrowser } from "../../store/browser";
import { control, corner } from "../../ui/control";
import type { MessageLinks } from "../../ui/MessageLinks";
import { ThreadScopeContext } from "./scope";
import { Button } from "../../ui/Button";
import { ContextMenu, MenuItem } from "../../ui/Menu";
import { focusRing, linkCursor, referenceHover } from "../../ui/styles";
import { LOCAL, threadOf } from "../../store/session";
import { browserBlocked, browserLabel, paneFor, openRecentBrowser } from "../workbench/browser/state";
import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import { Txt } from "../../ui/Txt";
import { webAddresses } from "./links";
import { stripAnsi } from "./ToolDetail";
import { externalWebLink, openWebLink } from "./open";
import { externalAllowed, loopbackLink, openExternal } from "../workbench/browser/forward";
import type { ThreadRef } from "../../store/types";

export function outputLinks(text: string): string[] {
  if (!text.includes(":")) return [];
  const plain = stripAnsi(text);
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

export function remoteLinks(thread?: ThreadRef | null): MessageLinks | undefined {
  if (!thread || thread.envId === LOCAL) return;
  return {
    address: (url) => {
      const href = externalWebLink(url);
      return href && loopbackLink(href) ? href : undefined;
    },
    render: (url, label) => <WebLink thread={thread} inline title={label} url={url} />,
  };
}

export function WebLink(props: { thread: ThreadRef; url: string; title?: string; inline?: boolean; testID?: string }) {
  const thread = () => threadOf(props.thread.threadId, props.thread.envId);
  const size = () => {
    if (props.inline) return "level";
    return props.title ? "step" : "small";
  };
  return (
    <ContextMenu trigger={
      <View testID={props.testID} role={props.inline ? "link" : "button"} focusable copyText={props.inline ? props.title : undefined}
        accessibilityLabel={props.title ?? t("browser.openUrl", { url: props.url })}
        class={`min-w-0 ${linkCursor} flex-row items-center gap-1.5 ${referenceHover} ${focusRing}`}
        classList={{ [`max-w-70 px-2 ${control[28].height} ${control[28].corner}`]: !props.title, [`max-w-full shrink ${corner.glyph}`]: !!props.title }}
        onPress={(event) => {
          const context = thread();
          if (context) openWebLink(props.url, event?.modifiers, context);
        }}>
        <If when={!props.title}><Icon name="web" size={14} tone="3" /></If>
        <Txt size={size()} tone="reference" lines={props.title ? undefined : 1} shrink>
          {props.title ?? props.url.replace(/^https?:\/\//, "")}
        </Txt>
        <If when={props.title && !props.inline}><Icon name="external" size={14} tone="reference" /></If>
      </View>
    }>
      <If when={nativeBrowser}>
        <MenuItem icon="workbench" label={t("browser.openPanel")} disabled={!!browserBlocked(props.thread) || thread()?.archived}
          onSelect={() => openRecentBrowser(props.thread, props.url)} />
      </If>
      <MenuItem icon="external" label={t("browser.externalOpen")} disabled={!externalAllowed(props.thread, props.url)}
        onSelect={() => void openExternal(props.url, props.thread)} />
      <MenuItem icon="copy" label={t("browser.copy")} onSelect={() => copyText(props.url, "link")} />
    </ContextMenu>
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
