import { Image, signal, View } from "nsh";
import { watch } from "../lib/reactive";
import { Txt } from "./Txt";

type AvatarSize = 16 | 20 | 28;

const boxes: Record<AvatarSize, string> = { 16: "size-4", 20: "size-5", 28: "size-7" };

export function Avatar(props: { name: string; src?: string | null; size: AvatarSize; square?: boolean }) {
  const broken = signal(false);
  watch(() => props.src, () => broken.set(false));
  const initial = () => props.name.trim().charAt(0).toUpperCase() || "?";
  return (
    <View class={`shrink-0 items-center justify-center overflow-hidden bg-surface-3 ${boxes[props.size]} ${props.square ? "rounded-(--radius-glyph)" : "rounded-full"}`} accessibilityElementsHidden>
      <If when={broken() ? null : props.src} else={<Txt size={props.size === 28 ? "ui" : "kbd"} weight="medium" tone="2">{initial()}</Txt>}>
        {(src) => <Image src={src()} class="h-full w-full object-cover" onError={() => broken.set(true)} />}
      </If>
    </View>
  );
}
