import { t } from "nsh/i18n";
import { Button, type ButtonVariant } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import type { TipProps } from "../ui/Tip";
import { copyFeedback } from "./feedback";

type CopyIconButtonProps = {
  label: string;
  text: () => string;
  size?: 20 | 24 | 26 | 28;
  iconSize?: 14 | 16 | 18;
  tip?: Omit<TipProps, "label">;
  testID?: string;
};

export function CopyIconButton(props: CopyIconButtonProps) {
  const copy = copyFeedback();
  return (
    <IconButton
      icon={copy.copied() ? "check" : "copy"}
      label={copy.copied() ? t("toast.copied") : props.label}
      size={props.size}
      iconSize={props.iconSize}
      tip={props.tip ?? true}
      testID={props.testID}
      onPress={() => copy.copy(props.text())}
    />
  );
}

type CopyButtonProps = {
  label: string;
  text: () => string;
  variant?: ButtonVariant;
  testID?: string;
};

export function CopyButton(props: CopyButtonProps) {
  const copy = copyFeedback();
  return (
    <Button
      icon={copy.copied() ? "check" : "copy"}
      label={copy.copied() ? t("toast.copied") : props.label}
      variant={props.variant}
      testID={props.testID}
      onPress={() => copy.copy(props.text())}
    />
  );
}
