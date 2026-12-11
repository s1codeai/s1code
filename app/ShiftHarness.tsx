import { cleanup, mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { t } from "nsh/i18n";
import { pressGate, rowsMayMove, setListOrigin, trackRow } from "./src/features/sidebar/shiftGuard";
import { ownInput } from "./src/lib/input";
import { later } from "./src/lib/timers";
import { Button } from "./src/ui/Button";
import { ListItem } from "./src/ui/ListItem";
import { Txt } from "./src/ui/Txt";

const order = signal(["a", "b", "c"]);
const picked = signal("");

function Row(props: { id: string }) {
  const gate = pressGate(() => props.id);
  let untrack: (() => void) | undefined;
  cleanup(() => untrack?.());
  return (
    <View
      class="w-full"
      ref={(view) => {
        untrack = trackRow(props.id, view);
      }}
      onLayout={rowsMayMove}
    >
      <ListItem
        testID={`row-${props.id}`}
        label={t("common.done")}
        onPressDown={gate.down}
        onPress={() => {
          if (gate.take()) picked.set(props.id);
        }}
      />
    </View>
  );
}

mount(() => {
  later(1000, () => order.set(["c", "a", "b"]));
  return (
    <Window id="shift" title={t("app.title")}>
      <View class="w-full gap-2 p-4" {...ownInput}>
        <Button label={t("sidebar.more")} testID="shuffle" onPress={() => order.set([...order()].reverse())} />
        <Txt testID="picked">{picked()}</Txt>
        <View ref={setListOrigin} class="w-full gap-1">
          <Each of={order()} key={(id) => id}>
            {(id) => <Row id={id()} />}
          </Each>
        </View>
      </View>
    </Window>
  );
});
