import { Image, View } from "nsh";
import { t } from "nsh/i18n";
import type { BrowserPane } from "../../../shared/panes";
import { Icon } from "../../../ui/Icon";
import { IconButton } from "../../../ui/IconButton";
import { Pressable } from "../../../ui/Pressable";
import { panel } from "../../../ui/styles";
import { Txt } from "../../../ui/Txt";
import { Spinner } from "../../../ui/motion";
import { sustained } from "../../../lib/reactive";
import { currentThread } from "../../../store/selection";
import { browserLabel, dismissPreview, showBrowser, startingBrowser } from "./state";
import { browserFeed } from "./surface";

export function BrowserOpening() {
  const opening = sustained(() => {
    const ref = currentThread();
    return !!ref && startingBrowser(ref);
  }, 160);
  const preparing = sustained(opening, 1500);
  return (
    <If when={opening()}>
      <View testID="browser-opening" class={`absolute right-4 top-12 z-30 flex-row items-center gap-2 px-3 py-2 shadow-md ${panel}`}>
        <Spinner size={14} /><Txt size="small" lines={2} shrink>{preparing() ? t("browser.preparing") : t("browser.opening")}</Txt>
      </View>
    </If>
  );
}

function Mini(props: { pane: BrowserPane }) {
  const feed = browserFeed(props.pane);
  return (
    <View testID="browser-mini" class={`absolute bottom-24 right-4 z-20 w-[286px] overflow-hidden shadow-md ${panel}`}>
      <View class="h-8 shrink-0 flex-row items-center gap-1.5 pl-2.5 pr-1">
        <Icon name="web" size={14} />
        <Txt size="small" tone="2" grow lines={1}>{browserLabel(props.pane)}</Txt>
        <IconButton icon="maximize" size={24} iconSize={14} label={t("browser.expandPreview")} testID="browser-mini-expand" onPress={() => showBrowser(props.pane)} />
        <IconButton icon="close" size={24} iconSize={14} label={t("browser.hidePreview")} testID="browser-mini-dismiss" onPress={() => dismissPreview(props.pane.id)} />
      </View>
      <View class="h-[170px] items-center justify-center overflow-hidden bg-surface-1">
        <Pressable label={t("browser.expandPreview")} shape="media" onPress={() => showBrowser(props.pane)}>
          <If when={feed.frame()} else={<View class="h-full items-center justify-center"><Spinner /></View>}>
            {(frame) => (
              <Image src={frame()} placeholder={feed.shown()} onLoad={feed.loaded} onError={feed.failed} fadeDuration={0}
                class="h-full w-full" style={{ objectFit: "contain" }} />
            )}
          </If>
        </Pressable>
      </View>
    </View>
  );
}

export function FloatingBrowser(props: { pane: BrowserPane }) {
  return <Each of={[props.pane]} key={(pane) => pane.id}>{(pane) => <Mini pane={pane()} />}</Each>;
}
