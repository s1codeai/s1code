import { t } from "nsh/i18n";
import { Button, type ButtonSize, type ButtonVariant } from "../ui/Button";
import { IconButton } from "../ui/IconButton";
import type { IconFit } from "../ui/styles";
import type { TipProps } from "../ui/Tip";
import { copyFeedback } from "./feedback";

type CopyIconButtonProps = {
  label: string;
  text: () => string;
  tip?: Omit<TipProps, "label">;
  testID?: string;
} & IconFit;

export function CopyIconButton(props: CopyIconButtonProps) {
  const copy = copyFeedback();
  return (
    <IconButton
      {...props}
      icon={copy.copied() ? "check" : "copy"}
      label={copy.copied() ? t("toast.copied") : props.label}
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
  size?: ButtonSize;
  testID?: string;
};

export function CopyButton(props: CopyButtonProps) {
  const copy = copyFeedback();
  return (
    <Button
      icon={copy.copied() ? "check" : "copy"}
      label={copy.copied() ? t("toast.copied") : props.label}
      variant={props.variant}
      size={props.size}
      testID={props.testID}
      onPress={() => copy.copy(props.text())}
    />
  );
}
