import { View, type JSX } from "nsh";
import { PITCH, RowControls, type RowHeight } from "./control";
import { classes } from "./styles";

type RowSpacing = "icons" | "mixed" | "buttons";
type RowPlace = "flow" | "navLead" | "pageStart" | "blockStart" | "messageStart" | "messageEnd" | "end" | "optionEnd" | "headEnd" | "overlay" | "panelOverlay" | "contentOverlay";
type RowFit = "fixed" | "shrink" | "grow";

const gaps: Record<RowSpacing, (height: RowHeight) => number> = {
  icons: (height) => PITCH - height,
  mixed: () => 4,
  buttons: () => 6,
};
const places: Record<RowPlace, string> = {
  flow: "",
  navLead: "ml-[3px]",
  pageStart: "-ml-2.5",
  blockStart: "-ml-2",
  messageStart: "-ml-1.5",
  messageEnd: "pr-1.5",
  end: "-mr-1",
  optionEnd: "-mr-1.5",
  headEnd: "mr-1.5",
  overlay: "absolute inset-y-0 right-0.5",
  panelOverlay: "absolute inset-y-0 right-1.5",
  contentOverlay: "absolute inset-y-0 right-1",
};

const fits: Record<RowFit, string> = { fixed: "shrink-0", shrink: "min-w-0 shrink", grow: "min-w-0 flex-1" };

export function ControlRow(props: {
  height: RowHeight;
  spacing?: RowSpacing;
  place?: RowPlace;
  fit?: RowFit;
  class?: string;
  testID?: string;
  children: JSX.Element;
}) {
  const gap = gaps[props.spacing ?? "icons"](props.height);
  return (
    <RowControls.Provider value={{ height: props.height, gap }}>
      <View testID={props.testID} class={classes("flex-row items-center", fits[props.fit ?? "fixed"], places[props.place ?? "flow"], props.class)} style={{ gap }}>
        {props.children}
      </View>
    </RowControls.Provider>
  );
}

export function FreshRow(props: { children: JSX.Element }) {
  return <RowControls.Provider value={undefined}>{props.children}</RowControls.Provider>;
}
