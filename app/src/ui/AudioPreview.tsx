import { AudioPlayer, cleanup, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { task } from "../lib/reactive";
import { LevelBar } from "./ContextBar";
import { IconButton } from "./IconButton";
import { Pressable } from "./Pressable";
import { Txt } from "./Txt";

export function mediaTime(seconds: number) {
  if (!Number.isFinite(seconds)) return "–:––";
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

export function AudioPreview(props: { url: string; name: string; onError: () => void; onOpen?: () => void; testID?: string }) {
  const duration = signal(Number.NaN);
  const position = signal(0);
  const playing = signal(false);
  const audio = new AudioPlayer(props.url);
  cleanup(() => audio.dispose());
  audio.on("load", (event) => duration.set(event.duration));
  audio.on("progress", (event) => position.set(event.currentTime));
  audio.on("end", () => playing.set(false));
  audio.on("error", props.onError);
  audio.preload();
  const toggle = task(async () => {
    if (playing()) {
      audio.pause();
      playing.set(false);
      return;
    }
    try {
      if (audio.state === "ended") audio.seek(0);
      await audio.play();
      playing.set(true);
    } catch {
      props.onError();
    }
  });
  const track = () => (
    <View class="w-full min-w-0 gap-1">
      <Txt size="small" lines={1} middle>{props.name}</Txt>
      <LevelBar share={duration() > 0 ? position() / duration() : 0} />
      <Txt size="kbd" tone="3" tabular>{position() > 0 ? `${mediaTime(position())} / ${mediaTime(duration())}` : mediaTime(duration())}</Txt>
    </View>
  );
  return (
    <View testID="asset-audio" class="max-w-full flex-row items-center justify-center gap-2 px-3" classList={{ "w-full": !!props.onOpen, "w-96": !props.onOpen }}>
      <IconButton variant="solid" testID="asset-audio-play" icon={playing() ? "pause" : "play"}
        label={playing() ? t("files.pause") : t("files.play")} onPress={() => void toggle()} busy={toggle.busy()} />
      <View class="min-w-0 flex-1">
        <If when={props.onOpen} else={track()}>
          {(open) => <Pressable shape="inline" label={t("files.preview", { name: props.name })} testID={props.testID} onPress={open()}>{track()}</Pressable>}
        </If>
      </View>
    </View>
  );
}
