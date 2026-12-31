import { Scroll, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { NearContext, nearScroll } from "../../lib/near";
import { chainedScroll, keptScroll } from "../../lib/scroll";
import { threadOf } from "../../store/session";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { ScrollChain } from "../../ui/RenderFrame";
import { ResultContext } from "../../ui/Result";
import { scrollbarTheme } from "../../ui/scrollbar";
import { markdownRendered } from "../workbench/files";
import { threadImageResolver } from "./images";
import { openLink } from "./open";
import { besideFile } from "./paths";

export function DocumentScroll(props: { place: string; testID: string; children: JSX.Element }) {
  const near = nearScroll();
  const kept = keptScroll(() => props.place);
  const wheel = chainedScroll(kept.contentOffset?.y);
  return (
    <NearContext.Provider value={near.step}>
      <ScrollChain.Provider value={wheel.chain}>
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="p-4" testID={props.testID} ref={wheel.ref} {...kept}
          onScroll={(event) => { near.scrolled(event.offset.y); wheel.scrolled(event); kept.onScroll(event); }}>
          {props.children}
        </Scroll>
      </ScrollChain.Provider>
    </NearContext.Provider>
  );
}

export function FileMarkdown(props: { text: string; place: string; envId: string | null; threadId: string | null; path: string }) {
  const host = ResultContext();
  const folder = () => props.path.split("/").slice(0, -1).join("/");
  const thread = () => (props.threadId ? threadOf(props.threadId, props.envId ?? undefined) : undefined);
  return (
    <DocumentScroll place={`preview:${props.place}`} testID="file-markdown">
      <Markdown windowed text={props.text} resolveImage={threadImageResolver(props.envId, props.threadId, folder())}
        onLinkPress={(url, modifiers) => openLink(besideFile(url, folder()), modifiers, thread(), host)} />
    </DocumentScroll>
  );
}

export function MarkdownToggle(props: { onToggle?: () => void }) {
  return (
    <IconButton
      icon={markdownRendered() ? "code" : "file"}
      size="small"
      label={markdownRendered() ? t("files.showSource") : t("files.showPreview")}
      tip
      onPress={() => { props.onToggle?.(); markdownRendered.set(!markdownRendered()); }}
      testID="file-markdown-toggle"
    />
  );
}
