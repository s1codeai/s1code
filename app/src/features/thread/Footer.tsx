import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { formatStamp } from "../../i18n/format";
import { IconButton } from "../../ui/IconButton";
import { isNarrow } from "../../ui/layout";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { prefs } from "../settings/prefs";
import { copyText } from "../../shared/feedback";
import { scopedTestId, ThreadScopeContext, type ThreadScope } from "./scope";

const hoveredTurn = signal<string | null>(null);

const turnKey = (scope: ThreadScope, turnId: string | undefined) => `${scope.threadId() ?? ""}:${turnId ?? ""}`;

export function turnHover(scope: ThreadScope, turnId: () => string | undefined) {
  return {
    onMouseEnter: () => hoveredTurn.set(turnKey(scope, turnId())),
    onMouseLeave: () => hoveredTurn.update((current) => (current === turnKey(scope, turnId()) ? null : current)),
  };
}

export function Footer(props: { itemId: string; endedAt: number }) {
  const scope = ThreadScopeContext();
  const copy = () => copyText(scope.item(props.itemId)?.text ?? "");
  const turnId = () => scope.item(props.itemId)?.turnId;
  const latest = () => scope.turns().at(-1)?.turnId === turnId();
  const shown = () => isNarrow() || latest() || hoveredTurn() === turnKey(scope, turnId());
  return (
    <View
      class="-ml-[5px] flex-row items-center gap-1 transition-opacity duration-150 focus-within:opacity-100"
      classList={{ "opacity-0": !shown(), "pb-5": isNarrow() && !latest() }}
      {...turnHover(scope, turnId)}
    >
      <IconButton
        icon="copy"
        iconSize={14}
        size={24}
        label={t("thread.copy")}
        tooltip={<Tip label={t("thread.copy")} placement="bottom" />}
        onPress={copy}
        testID={scopedTestId(scope, "copy-answer")}
      />
      <View class="pl-1">
        <Txt tone="4" tabular>
          {formatStamp(props.endedAt, prefs().timeFormat)}
        </Txt>
      </View>
    </View>
  );
}
