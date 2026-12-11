import { View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Button } from "../../../ui/Button";
import { Icon } from "../../../ui/Icon";
import { Txt } from "../../../ui/Txt";

export function ProviderBreadcrumb(props: { title: string; back: () => void; choose?: () => void; machine?: JSX.Element; disabled?: boolean }) {
  return (
    <View class="-ml-2 mb-3 flex-row flex-wrap items-center gap-0.5">
      <Button label={t("settings.page.providers")} icon="arrow-left" testID="provider-back" disabled={props.disabled} onPress={props.back} />
      <Icon name="chevron-right" size={12} tone="4" />
      <If when={props.machine}>
        {props.machine}
        <Icon name="chevron-right" size={12} tone="4" />
      </If>
      <If when={props.choose}>
        {(choose) => (
          <>
            <Button label={t("settings.provider.add")} disabled={props.disabled} onPress={choose()} />
            <Icon name="chevron-right" size={12} tone="4" />
          </>
        )}
      </If>
      <Txt weight="medium" shrink lines={1}>{props.title}</Txt>
    </View>
  );
}
