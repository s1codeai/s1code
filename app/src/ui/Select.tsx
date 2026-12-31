import { View, type JSX } from "nsh";
import { FailureMark, failureSlot, pressing } from "./failure";
import { Icon } from "./Icon";
import { fitMenuToTrigger, Menu, MenuItem, MenuNote, MenuSeparator } from "./Menu";
import { Txt } from "./Txt";
import { Widest } from "./Widest";
import { control } from "./control";
import { fieldFrame, focusRing } from "./styles";

export type SelectOption<V extends string = string> = {
  value: V;
  label: string;
  description?: string;
  detail?: string;
  short?: string;
  leading?: () => JSX.Element;
  disabled?: boolean;
  opens?: boolean;
};

export type SelectProps<V extends string = string> = {
  value: V;
  label: string;
  options: SelectOption<V>[];
  note?: string;
  mixed?: string;
  fill?: boolean;
  disabled?: boolean;
  testID?: string;
  onChange: (value: V) => void;
};

export function SelectTrigger(props: { text: string; texts: readonly string[]; leading?: () => JSX.Element; testID?: string; disabled?: boolean; fill?: boolean }) {
  const fit = fitMenuToTrigger();
  return (
    <View
      testID={props.testID}
      onLayout={({ bounds }) => fit(bounds.size.width)}
      role={props.disabled === true ? "button" : undefined}
      accessibilityState={props.disabled === true ? { disabled: true } : undefined}
      class={`group shrink-0 flex-row items-center gap-1.5 border-line-2 pr-[7px] pl-[9px] ${fieldFrame} ${control[28].height} ${focusRing}`}
      classList={{
        "max-w-[240px]": !props.fill, "w-full": props.fill === true,
        "hover:bg-surface-2 aria-expanded:bg-surface-2": props.disabled !== true,
        "opacity-40": props.disabled === true,
      }}
    >
      {props.leading?.()}
      <Widest texts={props.fill ? [] : props.texts} align="start" grow={props.fill}>
        <Txt lines={1} shrink>{props.text}</Txt>
      </Widest>
      <Icon name="chevron-down" size={12} tone="3" hoverTone="1" />
    </View>
  );
}

export function Select<V extends string>(props: SelectProps<V>) {
  const current = () => props.mixed ? undefined : props.options.find((option) => option.value === props.value) ?? props.options[0];
  const shown = (option?: SelectOption<V>) => option?.short ?? option?.label ?? "";
  const text = () => props.mixed ?? shown(current());
  const texts = () => props.options.map(shown);
  const explained = () => props.options.some((option) => option.description !== undefined);
  const failure = failureSlot();
  return (
    <View class="shrink-0 flex-row items-center gap-1.5">
    <FailureMark slot={failure} testID={props.testID ? `${props.testID}-failed` : undefined} />
    <If when={!props.disabled} else={<SelectTrigger text={text()} texts={texts()} leading={current()?.leading} testID={props.testID} fill={props.fill} disabled />}>
      <Menu
        label={props.label}
        align="end"
        wide={explained()}
        trigger={<SelectTrigger text={text()} texts={texts()} leading={current()?.leading} testID={props.testID} fill={props.fill} />}
      >
        <Each of={props.options} key={(option) => option.value}>
          {(option) => (
            <MenuItem
              testID={props.testID ? `${props.testID}-${option().value || "default"}` : undefined}
              checkable
              checked={!props.mixed && option().value === props.value}
              disabled={option().disabled}
              label={option().label}
              leading={option().leading?.()}
              description={option().description ?? option().detail}
              onSelect={() => {
                if (props.mixed || option().opens || option().value !== props.value) pressing(failure, () => props.onChange(option().value));
              }}
            />
          )}
        </Each>
        <If when={props.note}>
          {(note) => (
            <>
              <MenuSeparator />
              <MenuNote text={note()} />
            </>
          )}
        </If>
      </Menu>
    </If>
    </View>
  );
}
