import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { FloatingIconButton } from "../../ui/IconButton";
import { composerInset } from "../../ui/layout";
import { glide, Pop } from "../../ui/motion";
import { chipGap, NoticeChips, type NoticeChip } from "../../ui/NoticeChips";
import { Tip } from "../../ui/Tip";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";

const BUTTON = 28;
const GAP = 8;

export function ComposerShelf(props: { chips: NoticeChip[] }) {
  const scope = ThreadScopeContext();
  const width = signal(0);
  const chipsWidth = signal(0);
  const crowded = () => props.chips.length > 0 && composerInset + chipsWidth() + GAP > (width() - BUTTON) / 2;
  const room = () => Math.max(0, width() - 2 * composerInset - BUTTON - GAP);
  const slide = glide(crowded, () => scope.threadId(), "fold");
  return (
    <View class="relative z-20 h-0 w-full">
      <View class="absolute inset-x-0 bottom-0" style={{ height: BUTTON + GAP, pointerEvents: "box-none" }} onLayout={({ bounds }) => width.set(bounds.size.width)}>
        <View class="absolute bottom-0" style={{ left: composerInset, maxWidth: room() + chipGap }}>
          <NoticeChips chips={props.chips} identity={scope.threadId()} testID={scopedTestId(scope, "notice-chips")} room={width() ? room() : undefined} onWidth={(next) => chipsWidth.set(next)} />
        </View>
        <If when={scope.toLatest()}>
          {(go) => (
            <View ref={slide} class="absolute bottom-2" classList={{ "items-end": crowded(), "items-center": !crowded() }} style={{ left: composerInset, right: composerInset, pointerEvents: "box-none" }}>
              <Pop>
                <FloatingIconButton
                  icon="arrow-down"
                  label={t("thread.scrollToBottom")}
                  tooltip={<Tip label={t("thread.scrollToBottom")} placement="top" />}
                  onPress={() => go()()}
                  testID={scopedTestId(scope, "scroll-bottom")}
                />
              </Pop>
            </View>
          )}
        </If>
      </View>
    </View>
  );
}
