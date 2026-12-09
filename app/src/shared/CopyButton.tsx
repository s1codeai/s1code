import { t } from "nsh/i18n";
import { Button, type ButtonProps } from "../ui/Button";
import { IconButton, type IconButtonProps } from "../ui/IconButton";
import { copyFeedback } from "./feedback";

export function CopyIconButton(props: Omit<IconButtonProps, "icon" | "onPress"> & { text: () => string }) {
  const copy = copyFeedback();
  return (
    <IconButton
      {...props}
      icon={copy.copied() ? "check" : "copy"}
      label={copy.copied() ? t("toast.copied") : props.label}
      onPress={() => copy.copy(props.text())}
    />
  );
}

export function CopyButton(props: Omit<ButtonProps, "icon" | "onPress"> & { text: () => string }) {
  const copy = copyFeedback();
  return (
    <Button
      {...props}
      icon={copy.copied() ? "check" : "copy"}
      label={copy.copied() ? t("toast.copied") : props.label}
      onPress={() => copy.copy(props.text())}
    />
  );
}
