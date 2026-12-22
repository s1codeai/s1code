import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { FloatingIconButton } from "../../ui/IconButton";
import { glide, Pop } from "../../ui/motion";
import { NoticeChips, type NoticeChip } from "../../ui/NoticeChips";
import { Tip } from "../../ui/Tip";
import { scopedTestId, ThreadScopeContext } from "../thread/scope";

const BUTTON = 30;
const GAP = 8;

export function ComposerShelf(props: { chips: NoticeChip[] }) {
  const scope = ThreadScopeContext();
  const width = signal(0);
  const chipsWidth = signal(0);
  const crowded = () => props.chips.length > 0 && chipsWidth() + GAP > (width() - BUTTON) / 2;
  const slide = glide(crowded, () => scope.threadId());
  return (
    <View class="relative z-20 h-0 w-full">
      <View class="absolute inset-x-0 bottom-0" style={{ height: BUTTON + GAP, pointerEvents: "box-none" }} onLayout={({ bounds }) => width.set(bounds.size.width)}>
        <View class="absolute bottom-0 left-0" style={{ maxWidth: Math.max(0, width() - BUTTON - GAP) }}>
          <NoticeChips chips={props.chips} identity={scope.threadId()} testID={scopedTestId(scope, "notice-chips")} onWidth={(next) => chipsWidth.set(next)} />
        </View>
        <If when={scope.toLatest()}>
          {(go) => (
            <View ref={slide} class="absolute inset-x-0 bottom-[7px]" classList={{ "items-end": crowded(), "items-center": !crowded() }} style={{ pointerEvents: "box-none" }}>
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
