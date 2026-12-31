import { View } from "nsh";
import { t } from "nsh/i18n";
import { glide } from "../../ui/motion";
import type { DoneSink } from "./doneSink";
import { SectionBody, SectionHeader } from "./SectionHeader";
import { rowsMayMove } from "./shiftGuard";
import { doneListing, doneOpen } from "./view";
import { Rows } from "./WorkspaceSection";

export function DoneSection(props: { sink: DoneSink }) {
  const rise = glide(doneOpen, undefined, () => doneOpen() ? "fold" : false);
  return (
    <If when={doneListing().roots.length > 0}>
      <View testID="done-section" ref={(view) => { rise(view); props.sink.section(view); }} class="w-full" style={props.sink.drop()}
        onLayout={(event) => { props.sink.placed(event); rowsMayMove(); }}>
        <SectionHeader label={t("sidebar.done")} open={doneOpen()} count={doneListing().roots.length} testID="done-toggle" onToggle={props.sink.toggle} />
        <View ref={props.sink.body} onLayout={props.sink.headed} class="w-full transition-opacity ease-out" accessibilityElementsHidden={props.sink.sinking()}
          classList={{ "pointer-events-none": props.sink.moving(), "opacity-0 delay-120 duration-120": props.sink.sinking() }}>
          <SectionBody open={props.sink.shown()} count={doneListing().roots.length} still>
            <Rows roots={doneListing().roots} all={doneListing().kin} />
          </SectionBody>
        </View>
      </View>
    </If>
  );
}
