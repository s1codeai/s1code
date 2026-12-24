import { Scroll } from "nsh";
import { t } from "nsh/i18n";
import { keptScroll } from "../../lib/scroll";
import { IconButton } from "../../ui/IconButton";
import { Markdown } from "../../ui/Markdown";
import { scrollbarTheme } from "../../ui/scrollbar";
import { markdownRendered } from "../workbench/files";
import { threadImageResolver } from "./images";

export function FileMarkdown(props: { text: string; place: string; envId: string | null; threadId: string | null; path: string }) {
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="px-5 py-4" testID="file-markdown" {...keptScroll(() => `preview:${props.place}`)}>
      <Markdown windowed text={props.text} resolveImage={threadImageResolver(props.envId, props.threadId, props.path.split("/").slice(0, -1).join("/"))} />
    </Scroll>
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
