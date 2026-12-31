import { cleanup, signal, untracked, Video, View, type JSX, type Signal } from "nsh";
import { watch } from "../lib/reactive";

type Still = {
  key: string;
  src: string;
  view: Signal<JSX.Element>;
  duration: Signal<number | undefined>;
  failed: Signal<boolean>;
  shown: boolean;
};

const LIMIT = 6;

const stills = signal<Still[]>([]);

function take(key: string, src: string): Still {
  const kept = stills();
  const held = kept.find((still) => still.key === key && still.src === src && !still.failed());
  const still = held ?? { key, src, view: signal<JSX.Element>(null), duration: signal<number>(), failed: signal(false), shown: true };
  still.shown = true;
  let spare = LIMIT - 1;
  const rest = kept.filter((entry) => entry.key !== key && (entry.shown || spare-- > 0));
  stills.set([still, ...rest]);
  return still;
}

export function VideoStill(props: { place: string; src: string; onError: () => void; children: (duration: () => number | undefined) => JSX.Element }) {
  const still = untracked(() => take(props.place, props.src));
  cleanup(() => { still.shown = false; });
  watch(() => still.failed(), (failed) => { if (failed) props.onError(); });
  return (
    <View class="absolute inset-0">
      {() => still.view()}
      {props.children(still.duration)}
    </View>
  );
}

export function VideoStills() {
  return (
    <Each of={stills()} key={(still) => `${still.key}\n${still.src}`}>
      {(entry) => {
        const still = untracked(entry);
        still.view.set(
          <Video testID="asset-poster" class="absolute inset-0 object-cover" src={still.src} paused muted controls={false}
            onLoad={(event) => still.duration.set(event.duration)} onError={() => still.failed.set(true)} />,
        );
        return null;
      }}
    </Each>
  );
}
