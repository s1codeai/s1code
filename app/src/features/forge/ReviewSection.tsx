import { View, type JSX, type ViewRef } from "nsh";
import { Chevron, Reveal } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

export function ReviewSection(props: {
  open: boolean; toggle: () => void; label: string; children: JSX.Element;
  note?: string; actions?: JSX.Element; sectionRef?: (view: ViewRef) => void; testID?: string;
}) {
  return <View class="min-w-0" ref={props.sectionRef} testID={props.testID}>
    <View class="h-7 min-w-0 flex-row items-center gap-1">
      <View class="-ml-1 h-7 min-w-0 flex-1 flex-row">
        <Pressable shape="fill" label={props.label} expanded={props.open} onPress={props.toggle}>
          <Chevron open={props.open} size={12} />
          <Txt weight="medium" lines={1} shrink>{props.label}</Txt>
          <Txt size="small" tone="3" lines={1} shrink>{props.note}</Txt>
        </Pressable>
      </View>
      {props.actions}
    </View>
    <Reveal open={props.open} animate class="-mx-1" content={<View class="px-1 pb-1 pt-1">{props.children}</View>} />
  </View>;
}
