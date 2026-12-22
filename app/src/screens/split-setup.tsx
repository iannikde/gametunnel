import { Info, TriangleAlert } from "lucide-react";
import { useId } from "react";

import type { HostStatus } from "../requests/host";
import { useCouchStore } from "../store/couch-store";
import { useConfirm } from "../store/confirm-store";
import { useHostStore } from "../store/host-store";
import { completeRegions, eligibleGuest, splitGuestsReady } from "../store/split-layout";
import { useSplitStore } from "../store/split-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Notice } from "../ui/notice";
import { Switch } from "../ui/switch";
import { displayName } from "./format";
import { SplitEditor } from "./split-editor";

export function SplitSetup() {
  const title = useSplitStore((s) => s.selection?.title);
  const host = useHostStore((s) => s.status);
  const preview = useSplitStore((s) => s.preview);
  if (!title || !host) return null;
  return preview ? <MarkAreas host={host} /> : <ChooseGuests host={host} title={title} />;
}

function ChooseGuests({ host, title }: { host: HostStatus; title: string }) {
  const guests = useSplitStore((s) => s.guests);
  const assign = useSplitStore((s) => s.assign);
  const changeSeats = useSplitStore((s) => s.changeSeats);
  const hostView = useSplitStore((s) => s.hostView);
  const setHostView = useSplitStore((s) => s.setHostView);
  const reset = useSplitStore((s) => s.reset);
  const capture = useSplitStore((s) => s.capture);
  const loading = useSplitStore((s) => s.loading);
  const error = useSplitStore((s) => s.error);
  const prepare = useHostStore((s) => s.prepareCouch);
  const viewId = useId();
  const friends = host.friends.filter((friend) => friend.id !== host.host_id && eligibleGuest(friend));
  const missing = !host.enabled || friends.length < guests.length;
  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm text-muted">
        Wähle im Spiel festen Splitscreen. Du spielst auf Platz 1 mit Tastatur. Gäste nutzen Tastatur oder Gamepad. Halte je Gast einen
        Xbox-Platz auf deinem PC frei.
      </p>
      <div className="flex items-center gap-2">
        <p className="mr-auto font-medium">Plätze mit dir</p>
        {[2, 3, 4].map((count) => (
          <Button
            key={count}
            size="icon"
            aria-label={`${count} Plätze`}
            aria-pressed={count === guests.length + 1}
            variant={count === guests.length + 1 ? "action" : "secondary"}
            disabled={loading}
            onClick={() => changeSeats(count)}
          >
            {count}
          </Button>
        ))}
      </div>
      {missing && (
        <Notice icon={Info}>
          {host.enabled
            ? "Für jeden Gast muss ein anderer Freund mit Unterstützung für Browser-Spiele online sein."
            : "Starte zuerst das Hosten und verbinde deine Freunde per Link und Passwort."}
        </Notice>
      )}
      {host.enabled &&
        friends.length > 0 &&
        guests.map((guest, i) => {
          const person = friends.find((friend) => friend.id === guest);
          return (
            <Field
              key={i}
              label={`Platz ${i + 2}`}
              input={(wiring) => (
                <select
                  {...wiring}
                  className="h-11 w-full rounded-sm border border-border-control bg-surface px-3 text-base"
                  disabled={loading}
                  value={person?.id ?? ""}
                  onChange={(event) => assign(i, event.target.value)}
                >
                  <option value="">{guest && !person ? "Gast nicht mehr verbunden" : "Freund auswählen"}</option>
                  {friends
                    .filter((friend) => friend.id === guest || !guests.includes(friend.id))
                    .map((friend) => (
                      <option key={friend.id} value={friend.id}>
                        {displayName(friend, host.friends)}
                      </option>
                    ))}
                </select>
              )}
            />
          );
        })}
      <div className="flex items-center gap-2">
        <label htmlFor={viewId} className="flex min-h-11 flex-1 items-center text-sm">
          Eigene Ansicht vergrößern
        </label>
        <Switch id={viewId} label="Eigene Ansicht vergrößern" checked={hostView} disabled={loading} onCheckedChange={setHostView} />
      </div>
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
      {!missing && <p className="text-sm text-muted">Lokales Standbild von „{title}“</p>}
      <div className="flex flex-wrap justify-end gap-2">
        <Button onClick={reset}>Zurück</Button>
        {missing ? (
          <Button variant="action" onClick={prepare}>
            Freunde verbinden
          </Button>
        ) : (
          <Button variant="action" disabled={loading || !splitGuestsReady(host, guests)} onClick={() => void capture()}>
            {loading ? "Bild wird geladen …" : "Lokale Vorschau"}
          </Button>
        )}
      </div>
    </div>
  );
}

function MarkAreas({ host }: { host: HostStatus }) {
  const shareAudio = useCouchStore((s) => s.shareAudio);
  const preview = useSplitStore((s) => s.preview);
  const guests = useSplitStore((s) => s.guests);
  const regions = useSplitStore((s) => s.regions);
  const editing = useSplitStore((s) => !!s.drag || !!s.pixelDraft);
  const back = useSplitStore((s) => s.back);
  const start = useSplitStore((s) => s.start);
  const error = useSplitStore((s) => s.error);
  const busy = useHostStore((s) => s.busy);
  const formError = useHostStore((s) => s.formError);
  const confirm = useConfirm();
  if (!preview) return null;
  const ready = splitGuestsReady(host, guests);
  const names = guests.map((id) => {
    const friend = host.friends.find((f) => f.id === id);
    return friend ? displayName(friend, host.friends) : "Getrennt";
  });

  function ask(title: string) {
    const assignments = names.map((name, i) => `Platz ${i + 2} für ${name}`).join(", ");
    return confirm({
      title: "Ausschnitte teilen?",
      description: `„${title}“ · ${assignments}. Lade danach deine Gäste ein. Jeder steuert bei aktivem Spiel einen systemweit sichtbaren virtuellen Xbox-Controller. ${shareAudio ? "Alle Gäste hören den Ton des Programms einschließlich seiner Unterprozesse." : "Der Spielton bleibt aus."} GameTunnel lädt VIIPER 0.10.1 vorübergehend herunter (ca. 15 MB) und prüft die Datei. Deine Spieldateien bleiben unverändert. Lass das Fenster gleich groß. Die Ausschnitte bleiben fest, auch in Menüs. Mit Alt+Tab kommst du zurück.`,
      confirmLabel: "Runde starten",
    });
  }

  return (
    <div className="flex flex-col gap-2">
      <SplitEditor preview={preview} names={["Du", ...names]} busy={busy} />
      {!ready ? (
        <Notice icon={Info}>Ein Gast hat die Verbindung verloren. Gehe zurück und prüfe die Plätze.</Notice>
      ) : (
        formError && (
          <Notice tone="danger" icon={TriangleAlert}>
            {formError}
          </Notice>
        )
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button disabled={busy} onClick={() => back()}>
          Zurück
        </Button>
        <Button
          variant="action"
          disabled={busy || editing || !!error || !ready || !completeRegions(preview, regions)}
          onClick={() => void start(ask)}
        >
          {busy ? "Spiel startet …" : "Weiter"}
        </Button>
      </div>
    </div>
  );
}
