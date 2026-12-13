import { context, View, type JSX } from "nsh";
import { rowHitSlop, type HitSlop } from "./hitSlop";
import { classes } from "./styles";

export const ICON_GROUP_SIZE = 24;
const ICON_GROUP_GAP = 4;

const InGroup = context(false);

export function iconSlot(): { size?: 24; hitSlop: (inset: number) => number | HitSlop } {
  const grouped = InGroup();
  return {
    size: grouped ? ICON_GROUP_SIZE : undefined,
    hitSlop: (inset) => (grouped ? rowHitSlop(inset, ICON_GROUP_GAP, ICON_GROUP_GAP) : inset),
  };
}

export function IconGroup(props: { overlay?: boolean; testID?: string; children: JSX.Element }) {
  return (
    <InGroup.Provider value={true}>
      <View
        testID={props.testID}
        class={classes("shrink-0 flex-row items-center gap-1", props.overlay ? "absolute inset-y-0 right-1" : "-mr-1")}
      >
        {props.children}
      </View>
    </InGroup.Provider>
  );
}
