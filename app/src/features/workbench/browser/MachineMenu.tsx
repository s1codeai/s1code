import { View } from "nsh";
import { t } from "nsh/i18n";
import { copyText } from "../../../shared/feedback";
import { connectionDetail } from "../../../shared/connection";
import { EnvIndicator } from "../../../shared/EnvIndicator";
import { environmentName } from "../../../shared/names";
import { environmentOf, LOCAL } from "../../../store/session";
import type { EnvironmentView } from "../../../store/types";
import { ChoiceItem, Menu, MenuItem, MenuSeparator, MenuTrigger } from "../../../ui/Menu";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";

type Place = { machine: string; note?: string; compact: boolean };

const nameOf = (envId: string) => environmentName(environmentOf(envId), envId);

const away = (env: EnvironmentView) => env.kind === "remote" && env.connection !== "online";
const denied = (env: EnvironmentView) => env.kind === "remote" && !away(env) && !env.permissions?.previewForward;

export function MachineLabel(props: Place) {
  return (
    <View testID="browser-machine-label" class="max-w-28 shrink flex-row items-center gap-1 px-1.5"
      tooltip={<Tip label={nameOf(props.machine)} detail={props.note} />}>
      <EnvIndicator envId={props.machine} />
      <If when={!props.compact}><Txt lines={1} shrink size="small" tone="3">{nameOf(props.machine)}</Txt></If>
    </View>
  );
}

export function MachineMenu(props: Place & { machines: EnvironmentView[]; mapped?: string; choose: (envId: string) => void }) {
  return (
    <View class="max-w-38 shrink flex-row">
      <Menu label={t("browser.machine")} trigger={
        <MenuTrigger variant="toolbar" testID="browser-machine" truncate leading={<EnvIndicator envId={props.machine} />}
          label={props.compact || props.machine === LOCAL ? undefined : nameOf(props.machine)}
          trailing={<If when={props.mapped}><View testID="browser-mapped" class="size-1.25 shrink-0 rounded-full bg-fg-3" /></If>}
          tooltip={<Tip label={nameOf(props.machine)} detail={props.note} />} />
      }>
        <Each of={props.machines} key={(env) => env.envId}>
          {(env) => <ChoiceItem checked={env().envId === props.machine} leading={<EnvIndicator envId={env().envId} size={16} />}
            label={environmentName(env())} hint={away(env()) ? connectionDetail(env()) : undefined}
            description={denied(env()) ? t("browser.forwardDenied") : undefined} disabled={away(env()) || denied(env())}
            testID={`browser-machine-${env().envId}`} onSelect={() => props.choose(env().envId)} />}
        </Each>
        <If when={props.mapped}>
          {(address) => <>
            <MenuSeparator />
            <MenuItem icon="copy" label={t("browser.copyMapped")} path={address()} testID="browser-copy-mapped"
              onSelect={() => copyText(address(), "address")} />
          </>}
        </If>
      </Menu>
    </View>
  );
}
