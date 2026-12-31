import { computed, View, type JSX } from "nsh";
import { noteInput } from "../lib/input";
import { corner } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { ContextMenu } from "./Menu";
import { FoldEdge, FoldRow, Spinner, Ticker } from "./motion";
import { Pressable } from "./Pressable";
import { SkeletonBar } from "./Skeleton";
import type { Tone } from "./styles";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

export type DrawerLook = "plain" | "quiet" | "solid" | "busy" | "done" | "dim";
export type DrawerSide = { label: string; testID: string; disabled?: boolean; onPress: () => void };
export type DrawerFace = {
  testID: string;
  label: string;
  look: DrawerLook;
  failed?: boolean;
  blank?: boolean;
  tip?: string;
  note?: string;
  disabled?: boolean;
  steady?: boolean;
  side?: DrawerSide;
  run: () => void;
};

const looks: Record<DrawerLook, { fill: string; tone: Tone; weight?: "medium"; still: boolean }> = {
  plain: { fill: "bg-surface-2 group-hover:bg-surface-3", tone: "1", weight: "medium", still: false },
  quiet: { fill: "bg-surface-1 group-hover:bg-surface-2", tone: "2", still: false },
  solid: { fill: "bg-ink group-hover:opacity-90", tone: "on-ink", weight: "medium", still: false },
  busy: { fill: "bg-surface-1", tone: "2", still: true },
  done: { fill: "", tone: "2", still: true },
  dim: { fill: "bg-surface-1", tone: "3", still: true },
};

function lead(face: DrawerFace): { icon: IconName; tone: Tone } | undefined {
  if (face.look === "done") return { icon: "check", tone: "success" };
  return face.failed && face.look !== "busy" ? { icon: "alert-circle", tone: "destructive" } : undefined;
}

function Face(props: { face: DrawerFace }) {
  const look = () => looks[props.face.look];
  return (
    <If when={!props.face.blank} else={<SkeletonBar class="h-2 w-16" fill="soft" />}>
      <View class="max-w-full flex-row items-center gap-1.5 px-2">
        <If when={props.face.look === "busy"} else={
          <If when={lead(props.face)}>{(mark) => <Icon name={mark().icon} size={14} tone={mark().tone} />}</If>
        }>
          <Spinner size={14} tone="3" />
        </If>
        <Txt size="small" tone={look().tone} weight={look().weight} lines={1} shrink>{props.face.label}</Txt>
        <If when={props.face.note}>{(note) => <Txt size="small" tone="3" tabular>{note()}</Txt>}</If>
      </View>
    </If>
  );
}

function DrawerButton(props: { face: DrawerFace; menu: JSX.Element; animate: () => boolean; onMenuOpen?: () => void }) {
  const face = () => props.face;
  const wasSolid = computed<{ solid: boolean; before: boolean }>((held = { solid: false, before: false }) =>
    ({ solid: face().look === "solid", before: held.solid }));
  const back = () => wasSolid().before && (face().look === "plain" || face().look === "quiet");
  const side = computed<DrawerSide | undefined>((held) => face().side ?? held);
  return (
    <View class="h-7 w-full justify-end pb-[3px]" onTouchStart={(event) => {
      if (face().look !== "solid") return;
      noteInput();
      event.stopPropagation();
    }}>
      <View class="w-full flex-row items-center px-2">
        <View class="min-w-0 flex-1">
          <ContextMenu onOpenChange={(open) => { if (open) props.onMenuOpen?.(); }} trigger={
            <Pressable shape="drawer" label={face().label} testID={face().testID} keepDisabledOpacity={face().look !== "plain" || face().steady === true}
              disabled={face().disabled === true || looks[face().look].still}
              tooltip={face().tip && face().tip !== face().label ? <Tip label={face().tip ?? ""} placement="left" /> : undefined}
              onPress={() => face().run()}>
              <View class={`h-6 w-full overflow-hidden transition-colors duration-130 ease-out ${corner.compact}`} classList={{ [looks[face().look].fill]: true }}>
                <Ticker value={face()} swap={`${face().look === "dim" ? "dim" : ""}${face().failed ? "!" : ""}${face().label}`} back={back()} animate={props.animate}>
                  {(shown) => <Face face={shown()} />}
                </Ticker>
              </View>
            </Pressable>
          }>{props.menu}</ContextMenu>
        </View>
        <FoldEdge open={face().side !== undefined} clip bleed class="pl-1">
          <If when={side()}>
            {(value) => (
              <Pressable shape="drawerSide" label={value().label} testID={value().testID} disabled={value().disabled} onPress={value().onPress}>
                <View class="h-6 justify-center px-2"><Txt size="small" tone="2" hoverTone="1" lines={1}>{value().label}</Txt></View>
              </Pressable>
            )}
          </If>
        </FoldEdge>
      </View>
    </View>
  );
}

export function ActionDrawer(props: { face?: DrawerFace; menu: JSX.Element; testID: string; animate: () => boolean; onMenuOpen?: () => void }) {
  const face = computed<DrawerFace | undefined>((held) => props.face ?? held);
  return (
    <FoldRow open={props.face !== undefined} animate={props.animate} testID={props.testID}>
      <If when={face()}>
        {(shown) => <DrawerButton face={shown()} menu={props.menu} animate={props.animate} onMenuOpen={props.onMenuOpen} />}
      </If>
    </FoldRow>
  );
}
