import { View, type JSX } from "nsh";
import { Button } from "../../ui/Button";
import { ControlRow } from "../../ui/ControlRow";
import { isNarrow } from "../../ui/layout";
import { SettingsHeader } from "../../ui/Setting";
import { leaveSubpage } from "./navigation";

export function SubpageHeader(props: {
  parent: string;
  title: string;
  description?: string;
  lead?: JSX.Element;
  editor?: JSX.Element;
  titleTrailing?: JSX.Element;
  trailing?: JSX.Element;
  back?: () => void;
  disabled?: boolean;
}) {
  return (
    <View>
      <If when={!isNarrow()}>
        <ControlRow height={28} place="pageStart" class="mb-1">
          <Button icon="arrow-left" label={props.parent} testID="settings-subpage-back" disabled={props.disabled}
            onPress={() => { if (props.back) props.back(); else leaveSubpage(); }} />
        </ControlRow>
      </If>
      <SettingsHeader title={props.title} description={props.description} lead={props.lead} editor={props.editor} titleTrailing={props.titleTrailing} trailing={props.trailing} />
    </View>
  );
}
