import { type JSX, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { control, corner } from "./control";
import { AroundMenu, heldFill, RowHold } from "./RowHold";
import { classes, focusRing, linkCursor, pressScale, referenceHover } from "./styles";

type PressableShape = "filter" | "media" | "line" | "link" | "branch" | "row" | "block" | "band" | "inline" | "reference" | "fill" | "option" | "choice" | "askChoice" | "dockHead" | "cardFill" | "cardText" | "card" | "item" | "dock" | "dockCompact" | "reel" | "float" | "knob" | "emote" | "chip" | "context" | "mark" | "rowMark" | "header" | "buttonPrimary" | "buttonArrow" | "rowPrimary" | "rowArrow" | "drawer" | "drawerSide" | "softPrimary" | "softArrow" | "solidPrimary" | "solidArrow" | "answer";

export type PressableProps = {
  label: string;
  description?: string;
  children: JSX.Element;
  expanded?: boolean;
  selected?: boolean;
  disabled?: boolean;
  focusable?: boolean;
  keepDisabledOpacity?: boolean;
  shape?: PressableShape;
  highlightSelected?: boolean;
  opensUrl?: boolean;
  tooltip?: JSX.Element;
  testID?: string;
  buttonRef?: (button: ViewRef) => void;
  onPress: () => void;
  onPressDown?: () => void;
  onHoverChange?: (hovered: boolean) => void;
};

const shapes: Record<PressableShape, string> = {
  media: `h-full w-full ${corner.box}`,
  line: `self-start max-w-full ${corner.glyph}`,
  link: `min-w-0 max-w-full shrink flex-row items-center ${corner.glyph}`,
  branch: `min-w-0 max-w-full shrink flex-row items-center px-1 hover:bg-surface-2 ${control[24].height} ${control[24].corner}`,
  inline: corner.glyph,
  reference: `${corner.glyph} ${linkCursor} ${referenceHover}`,
  fill: `h-full min-w-0 flex-1 flex-row items-center gap-1 ${corner.row}`,
  row: `w-full hover:bg-surface-2 ${corner.row}`,
  block: `-mx-2 -my-1.5 px-2 py-1.5 hover:bg-surface-2 ${corner.row}`,
  band: "w-full hover:bg-surface-2",
  option: `w-full shrink-0 flex-row items-center gap-2 px-2.5 hover:bg-surface-2 ${control[32].height} ${control[32].corner}`,
  choice: `w-full hover:bg-surface-2 ${corner.box}`,
  askChoice: `w-full hover:bg-surface-2 ${corner.card}`,
  answer: `min-h-10 w-full flex-row items-center gap-2.5 border border-line-2 bg-raised px-3 py-2 hover:bg-surface-2 selected:border-fg-4 selected:bg-surface-2 ${corner.card} ${pressScale}`,
  dockHead: `w-full flex-row items-center gap-2 pl-2 pr-2 hover:bg-surface-2 ${control[32].height} ${control[32].corner}`,
  cardFill: `h-7 min-w-0 flex-1 flex-row items-center px-2 hover:bg-surface-2 ${corner.row}`,
  cardText: `h-7 min-w-0 flex-1 flex-row items-center px-2 ${corner.row}`,
  card: corner.card,
  item: corner.bubble,
  dock: `relative h-full min-w-0 flex-1 flex-row items-center justify-center gap-1.5 ${corner.card}`,
  dockCompact: `relative h-full min-w-0 flex-1 flex-row items-center justify-center gap-1.5 ${corner.row}`,
  float: `shrink-0 items-center justify-center hover:bg-surface-2 ${control[36].square} ${control[36].corner} ${pressScale}`,
  knob: `shrink-0 items-center justify-center bg-surface-3 hover:bg-surface-4 selected:bg-knob ${control[28].square} ${corner.round} ${pressScale}`,
  reel: "h-full shrink-0 flex-row items-center gap-[7px] px-[13px]",
  emote: `items-center justify-center hover:bg-surface-2 selected:bg-surface-3 ${control[28].square} ${control[28].corner} ${pressScale}`,
  chip: `flex-row items-center px-2 hover:bg-surface-2 selected:bg-surface-3 ${control[28].height} ${control[28].corner} ${pressScale}`,
  filter: `min-w-0 max-w-full flex-row items-center gap-1 bg-surface-2 pl-2.5 pr-1.5 hover:bg-surface-3 ${control[24].height} ${corner.round} ${pressScale}`,
  context: `min-w-0 shrink hover:bg-surface-2 ${corner.round} ${pressScale}`,
  mark: "h-3 w-6 justify-center pl-1",
  rowMark: `-mx-1 shrink-0 items-center justify-center hover:bg-surface-2 ${control[24].square} ${control[24].corner} ${pressScale}`,
  header: `h-full min-w-0 flex-1 flex-row items-center px-1 ${corner.row}`,
  buttonPrimary: `min-w-0 shrink hover:bg-surface-2 ${corner.compactStart} ${pressScale}`,
  buttonArrow: `shrink-0 ${corner.compactEnd}`,
  rowPrimary: `min-w-0 flex-1 hover:bg-surface-2 ${corner.rowStart} ${pressScale}`,
  rowArrow: `shrink-0 ${corner.rowEnd}`,
  drawerSide: `shrink-0 hover:bg-surface-2 ${control[24].corner}`,
  drawer: `w-full ${control[24].height} ${control[24].corner} ${pressScale}`,
  softPrimary: "min-w-0 flex-1 hover:bg-surface-4",
  softArrow: "shrink-0",
  solidPrimary: "min-w-0 flex-1 hover:opacity-90",
  solidArrow: "shrink-0",
};

const split = new Set<PressableShape>(["buttonPrimary", "buttonArrow", "rowPrimary", "rowArrow", "softPrimary", "softArrow", "solidPrimary", "solidArrow"]);

export function Pressable(props: PressableProps) {
  const detail = () => props.shape !== undefined && split.has(props.shape);
  const disabledOpacity = () => detail() || props.keepDisabledOpacity ? "" : "disabled:opacity-40";
  const around = AroundMenu();
  const look = () => shapes[props.shape ?? "line"];
  const highlight = () => props.highlightSelected !== false && (props.shape === "row" || props.shape === "band" || props.shape === "option");
  return (
    <BaseButton
      testID={props.testID}
      ref={(button) => props.buttonRef?.(button)}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      selected={props.selected}
      expanded={props.expanded}
      disabled={props.disabled}
      focusable={props.focusable}
      tooltip={props.tooltip}
      onPress={props.onPress}
      onPressDown={props.onPressDown}
      onMouseEnter={props.onHoverChange && (() => props.onHoverChange?.(true))}
      onMouseLeave={props.onHoverChange && (() => props.onHoverChange?.(false))}
      class={classes("group", disabledOpacity(), focusRing, look())}
      classList={{
        [linkCursor]: props.opensUrl === true && props.disabled !== true,
        "opacity-65": detail() && props.disabled === true && !props.keepDisabledOpacity,
        "selected:bg-surface-2": highlight(),
        [heldFill(look())]: around?.() === true && !props.selected,
      }}
    >
      <RowHold>{props.children}</RowHold>
    </BaseButton>
  );
}
