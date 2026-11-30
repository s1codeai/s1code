import { Text } from "nsh";
import { Button as BaseButton } from "nsh/base";

export type ButtonVariant = "solid" | "ghost" | "outline";

export type ButtonProps = {
  label: string;
  variant?: ButtonVariant;
  disabled?: boolean;
  selected?: boolean;
  busy?: boolean;
  testID?: string;
  onPress?: () => void;
};

export function Button(props: ButtonProps) {
  const variant = () => props.variant ?? "ghost";
  return (
    <BaseButton
      testID={props.testID}
      disabled={props.disabled}
      selected={props.selected}
      busy={props.busy}
      onPress={props.onPress}
      class="group h-7 flex-row items-center justify-center rounded-full px-3 transition-colors duration-100 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
      classList={{
        "bg-ink hover:opacity-90 active:opacity-75": variant() === "solid",
        "hover:bg-surface-1 active:bg-surface-2 selected:bg-surface-3": variant() === "ghost",
        "border border-line-2 hover:bg-surface-1 active:bg-surface-2 selected:bg-surface-2": variant() === "outline",
      }}
    >
      <Text
        class="text-[13px] leading-[18px] font-medium"
        classList={{
          "text-raised": variant() === "solid",
          "text-text-2 group-hover:text-text-1 group-selected:text-text-1": variant() !== "solid",
        }}
      >
        {props.label}
      </Text>
    </BaseButton>
  );
}
