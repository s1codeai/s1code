import type { IconName } from "../../ui/icons";

export function favoriteIcon(on: boolean): IconName {
  return on ? "favorited" : "favorite";
}
