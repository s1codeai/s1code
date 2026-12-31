import { untracked, Video, type VideoRef } from "nsh";
import { rememberRecent } from "../lib/collections";

const places = new Map<string, number>();

export function VideoPlayer(props: { src: string; place: string; label: string; paused: boolean; muted?: boolean; testID?: string; onError?: () => void }) {
  let player: VideoRef | undefined;
  let loaded = false;
  const place = untracked(() => props.place);
  return (
    <Video ref={(view) => { player = view; }} testID={props.testID} src={props.src} controls paused={props.paused} muted={props.muted === true}
      accessibilityLabel={props.label} class="h-full w-full object-contain" onError={props.onError}
      onLoad={() => {
        loaded = true;
        const at = places.get(place);
        if (at) player?.seek(at);
      }}
      onProgress={({ currentTime }) => { if (loaded && currentTime > 0) rememberRecent(places, place, currentTime, 50); }}
      onEnd={() => { places.delete(place); }} />
  );
}
