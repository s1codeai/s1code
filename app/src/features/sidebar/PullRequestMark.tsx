import { View } from "nsh";
import { t } from "nsh/i18n";
import { Icon } from "../../ui/Icon";
import { Swap } from "../../ui/motion";
import { Txt } from "../../ui/Txt";
import type { PullRequestMarkState } from "./gitHint";

export function PullRequestMark(props: { state: PullRequestMarkState; label: string; identity: string; testID?: string }) {
  return (
    <View testID={props.testID} accessibilityLabel={props.label} class="shrink-0 flex-row items-center gap-0.5">
      <View class="size-3.5 items-center justify-center">
        <Swap value={`${props.state.icon}:${props.state.tone}`} identity={props.identity}>
          <Icon name={props.state.icon} size={14} tone={props.state.tone} />
        </Swap>
      </View>
      <If when={props.state.extra > 0}>
        <Txt size="small" opticalCenter="label" tone={props.state.tone} tabular>{t("sidebar.git.more", { count: props.state.extra })}</Txt>
      </If>
    </View>
  );
}
