import { View } from "nsh";
import { Icon } from "./Icon";
import { Menu, MenuItem, MenuNote, MenuSeparator } from "./Menu";
import { Txt } from "./Txt";

export type SelectOption<V extends string = string> = { value: V; label: string; description?: string; disabled?: boolean };

export type SelectProps<V extends string = string> = {
  value: V;
  label: string;
  options: SelectOption<V>[];
  note?: string;
  disabled?: boolean;
  testID?: string;
  onChange: (value: V) => void;
};

function SelectTrigger(props: { text: string; testID?: string; disabled?: boolean }) {
  return (
    <View
      testID={props.testID}
      class="group h-[26px] max-w-[240px] shrink-0 flex-row items-center gap-1.5 rounded-(--radius-row) border border-line-2 bg-raised pr-[7px] pl-[9px] hover:bg-surface-1 aria-expanded:bg-surface-1"
      classList={{ "opacity-40": props.disabled === true }}
    >
      <Txt lines={1} shrink>
        {props.text}
      </Txt>
      <Icon name="chevron-down" size={12} tone="3" hoverTone="1" />
    </View>
  );
}

export function Select<V extends string>(props: SelectProps<V>) {
  const current = () => props.options.find((option) => option.value === props.value) ?? props.options[0];
  return (
    <If when={!props.disabled} else={<SelectTrigger text={current()?.label ?? ""} testID={props.testID} disabled />}>
      <Menu
        testID={props.testID}
        label={props.label}
        align="end"
        width="narrow"
        trigger={<SelectTrigger text={current()?.label ?? ""} testID={props.testID} />}
      >
        <Each of={props.options} key={(option) => option.value}>
          {(option) => (
            <MenuItem
              testID={props.testID ? `${props.testID}-${option().value || "default"}` : undefined}
              checkable
              checked={option().value === props.value}
              disabled={option().disabled}
              label={option().label}
              description={option().description}
              onSelect={() => {
                if (option().value !== props.value) props.onChange(option().value);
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
  );
}
