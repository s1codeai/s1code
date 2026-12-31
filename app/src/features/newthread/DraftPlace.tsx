import { environmentOf, isLive, isOnline } from "../../store/session";
import { placeNote, StatusText } from "../composer/PlaceLabel";
import { placeStatus } from "../composer/placeStatus";

export function draftPlace(envId: () => string) {
  const status = placeStatus(envId, envId);
  const progress = () => {
    const current = status();
    return current?.state === "updating" || current?.state === "done" ? current : undefined;
  };
  const lost = () => (!progress() && isLive() && !isOnline(envId()) ? environmentOf(envId()) : undefined);
  return { progress, lost };
}

export function DraftPlaceNote(props: { place: ReturnType<typeof draftPlace> }) {
  return (
    <If when={placeNote(props.place.progress())}>{(status) => <StatusText status={status()} />}</If>
  );
}
