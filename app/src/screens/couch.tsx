import { Download, ExternalLink, Gamepad2, Info, Monitor, Pause, Play, RefreshCw, RotateCw, Sofa, TriangleAlert } from "lucide-react";
import { lazy, Suspense, useEffect, useId } from "react";

import type { HostStatus } from "../requests/host";
import { useConfirm } from "../store/confirm-store";
import { useCouchStore } from "../store/couch-store";
import { useHostStore } from "../store/host-store";
import { useHttpsStore } from "../store/https-store";
import { usePongStore } from "../store/pong-store";
import { useSelfInviteStore } from "../store/self-invite-store";
import { eligibleGuest } from "../store/split-layout";
import { useSplitStore } from "../store/split-store";
import { useStreamStore } from "../store/stream-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Item } from "../ui/item";
import { DialogActions } from "../ui/motion/dialog";
import { Switch } from "../ui/switch";
import { Notice } from "../ui/notice";
import { OpenError, PlayButton, usePlayGame } from "./browser-play";
import { CouchInvites } from "./host-web";
import { FpsSelect, StreamSettings, StreamError } from "./stream-settings";

const SplitSetup = lazy(() => import("./split-setup").then((module) => ({ default: module.SplitSetup })));

export function CouchIntro() {
  const pongEnabled = usePongStore((s) => s.enabled);
  const change = useHostStore((s) => s.setAddStep);
  const start = useHostStore((s) => s.startCouch);
  const settings = useStreamStore((s) => s.settings);
  const saving = useStreamStore((s) => s.busy);
  const reset = useCouchStore((s) => s.reset);
  const error = useHostStore((s) => s.formError);
  const busy = useHostStore((s) => s.busy);
  const https = useHttpsStore((s) => s.status);
  const checking = useHttpsStore((s) => s.busy);
  const refresh = useHttpsStore((s) => s.refresh);
  const prepare = useHostStore((s) => s.prepareCouch);
  const test = useSelfInviteStore((s) => s.enabled);
  const ready = useHostStore((s) => !!s.status?.enabled && s.status.friends.some(eligibleGuest));
  const play = usePlayGame();

  useEffect(() => {
    void refresh();
    return reset;
  }, [refresh, reset]);

  async function pong() {
    const gameId = await start(null, false, settings.resolution, settings.fps);
    if (gameId) await play({ gameId });
  }

  return (
    <>
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
      {https === "unsupported" ? (
        <Notice icon={Info}>Für Couch-Koop brauchst du Windows.</Notice>
      ) : (
        <>
          {pongEnabled && (
            <div className="flex flex-col gap-2 border-b border-border pb-4">
              <h3 className="flex items-center gap-2 font-semibold">
                <Icon icon={Sofa} /> Doppel-Pong
              </h3>
              <p className="text-sm text-muted">
                Test ohne Treiber. Schafft zusammen zwölf Ballwechsel! Du spielst links mit W und S. Rechts steuern die Pfeiltasten, bis
                dein Gast übernimmt.
              </p>
              <div className="flex items-end gap-3">
                <FpsSelect disabled={busy || saving} />
                <Button className="flex-1" variant="action" disabled={busy || checking || saving} onClick={() => void pong()}>
                  <Icon icon={ExternalLink} size={16} /> Pong öffnen
                </Button>
              </div>
              <StreamError />
            </div>
          )}
          <div className="flex flex-col gap-2">
            <h3 className="flex items-center gap-2 font-semibold">
              <Icon icon={Monitor} /> Eigenes Spiel
            </h3>
            <p className="text-sm text-muted">
              Bis zu drei Gäste sehen das ganze Spiel oder ihren Ausschnitt. Experimentell unter Windows 11 x64, mit optionalem Spielton.
            </p>
            <Button variant={pongEnabled ? "secondary" : "action"} disabled={busy} onClick={() => change("window")}>
              Spielfenster auswählen
            </Button>
          </div>
        </>
      )}
      {https !== "unsupported" && (
        <p className="text-sm text-muted">
          {test
            ? "Zum Testen wähle nach dem Start beim Spiel „Einladen“ und dann „Ich (Relay-Test)“."
            : ready
              ? "Nach dem Start lädst du deine Gäste direkt beim Spiel ein."
              : "Für getrennte Ausschnitte zuerst Hosten starten und Freunde per Link verbinden."}
        </p>
      )}
      <DialogActions>
        <Button disabled={busy} onClick={() => change("pick")}>
          Zurück
        </Button>
        {!ready && !test && https !== "unsupported" && (
          <Button disabled={busy} onClick={prepare}>
            Freunde verbinden
          </Button>
        )}
      </DialogActions>
    </>
  );
}

export function WindowSetup() {
  const options = useCouchStore((s) => s.options);
  const windowId = useCouchStore((s) => s.windowId);
  const audioId = useId();
  const saving = useStreamStore((s) => s.busy);
  const shareAudio = useCouchStore((s) => s.shareAudio);
  const setAudio = useCouchStore((s) => s.setAudio);
  const choose = useCouchStore((s) => s.choose);
  const refresh = useCouchStore((s) => s.refresh);
  const reset = useCouchStore((s) => s.reset);
  const start = useCouchStore((s) => s.startWindow);
  const installing = useCouchStore((s) => s.installingDriver);
  const loading = useCouchStore((s) => s.loading);
  const loadError = useCouchStore((s) => s.error);
  const change = useHostStore((s) => s.setAddStep);
  const busy = useHostStore((s) => s.busy);
  const formError = useHostStore((s) => s.formError);
  const confirm = useConfirm();
  const error = loadError ?? formError;
  const begin = useSplitStore((s) => s.begin);
  const split = useSplitStore((s) => !!s.selection);
  const resetSplit = useSplitStore((s) => s.reset);

  useEffect(() => {
    void refresh();
    return () => {
      reset();
      resetSplit();
    };
  }, [refresh, reset, resetSplit]);

  if (split) {
    return (
      <Suspense fallback={<p role="status">Bildaufteilung wird geladen …</p>}>
        <SplitSetup />
      </Suspense>
    );
  }

  function ask(title: string) {
    return confirm({
      title: "Virtuellen Controller starten?",
      description: `GameTunnel lädt VIIPER 0.10.1 vorübergehend herunter (ca. 15 MB) und prüft die Datei. Der virtuelle Xbox-Controller ist für alle Programme sichtbar. Dein Gast sieht „${title}“ und steuert den Controller, solange dieses Fenster im Vordergrund ist. ${shareAudio ? "Er hört auch den Ton des Programms einschließlich seiner Unterprozesse." : "Der Spielton bleibt aus."} Deine Spieldateien bleiben unverändert.`,
      confirmLabel: "Controller starten",
    });
  }

  return (
    <>
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
      {installing ? (
        <div className="flex flex-col gap-2">
          <p className="font-medium">GameTunnel richtet den Controller ein …</p>
          <progress aria-label="Treiber herunterladen und installieren" className="h-2 w-full accent-action" />
          <p className="text-sm text-muted">Bestätige die Nachfrage von Windows. Es gibt keinen automatischen Neustart.</p>
        </div>
      ) : loading ? (
        <p role="status">Suche nach Spielfenstern …</p>
      ) : !options ? null : !options.supported ? (
        <Notice icon={Info}>Für ein eigenes Spielfenster brauchst du Windows 11 x64.</Notice>
      ) : options.restart_required ? (
        <Notice icon={RotateCw}>
          Der Treiber ist installiert. Speichere deine Arbeit und starte Windows neu. Öffne GameTunnel danach ohne Administratorrechte.
        </Notice>
      ) : !options.driver ? (
        <DriverSetup failed={!!loadError} />
      ) : (
        <>
          <Field
            label="Dein Spielfenster"
            description={options.minimized.includes(windowId) ? "Öffne das minimierte Spiel selbst für die Vorschau." : undefined}
            input={(wiring) => (
              <select
                {...wiring}
                name="window"
                className="h-11 w-full rounded-sm border border-border-control bg-surface px-3 text-base"
                value={windowId}
                disabled={!options.windows.length || busy}
                onChange={(event) => choose(event.target.value)}
              >
                <option value="">{options.windows.length ? "Fenster auswählen" : "Kein Fenster gefunden"}</option>
                {options.windows.map(([id, title]) => (
                  <option value={id} key={id}>
                    {options.minimized.includes(id) ? `Minimiert · ${title}` : title}
                  </option>
                ))}
              </select>
            )}
          />
          <div className="flex flex-col gap-1">
            <StreamSettings disabled={busy || saving} />
            <div className="flex items-center justify-between gap-3">
              <label htmlFor={audioId} className="flex min-h-11 flex-1 items-center text-sm font-medium">
                Spielton teilen
              </label>
              <Switch id={audioId} label="Spielton teilen" checked={shareAudio} onCheckedChange={setAudio} disabled={busy || !windowId} />
            </div>
          </div>
          <div className="flex flex-wrap gap-2 text-center">
            <div className="flex flex-1 flex-col gap-1">
              <Button className="px-3!" disabled={busy || saving || !windowId} variant="action" onClick={() => void start(ask)}>
                Ganzes Fenster teilen
              </Button>
              <p className="text-sm text-muted">Ein Gast</p>
            </div>
            <div className="flex flex-1 flex-col gap-1">
              <Button className="px-3!" disabled={busy || saving || !windowId} onClick={begin}>
                Bild aufteilen
              </Button>
              <p className="text-sm text-muted">Bis zu 3 Gäste</p>
            </div>
          </div>
        </>
      )}
      <DialogActions>
        <Button disabled={busy} onClick={() => change("couch")}>
          Zurück
        </Button>
        {!installing && options?.supported !== false && (
          <Button disabled={busy || loading} onClick={() => void refresh()}>
            <Icon icon={RefreshCw} size={16} /> Erneut prüfen
          </Button>
        )}
      </DialogActions>
    </>
  );
}

function DriverSetup({ failed }: { failed: boolean }) {
  const setup = useCouchStore((s) => s.setupDriver);
  const openDriver = useCouchStore((s) => s.openDriver);
  const confirm = useConfirm();

  function ask() {
    return confirm({
      title: "Treiber installieren?",
      description:
        "GameTunnel lädt usbip-win2 0.9.8.1 (26 MB) und prüft die Datei. Der Hersteller empfiehlt vorher einen Wiederherstellungspunkt. Windows fragt nach Administratorrechten. Der Treiber bleibt für alle Benutzer installiert. Starte Windows danach selbst neu.",
      confirmLabel: "Treiber installieren",
    });
  }

  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm">
        Für ein eigenes Spielfenster brauchst du als Host einmalig einen Treiber für virtuelle Controller. Deine Gäste müssen ihn nicht
        installieren.
      </p>
      <p className="text-sm text-muted">26 MB · Administratorrechte und Neustart nötig</p>
      <Button variant="action" onClick={() => void setup(ask)}>
        <Icon icon={Download} size={16} /> Couch-Koop einrichten
      </Button>
      {failed && (
        <Button variant="ghost" onClick={() => void openDriver()}>
          <Icon icon={ExternalLink} size={16} /> Treiberseite öffnen
        </Button>
      )}
    </div>
  );
}

function ControllerStatus({ gameId }: { gameId: string }) {
  const watch = useCouchStore((s) => s.watch);
  const status = useCouchStore((s) => s.status);
  useEffect(() => watch(gameId), [watch, gameId]);
  return (
    <p role="status" className="text-sm wrap-anywhere">
      {status ?? "Spiel wird vorbereitet …"}
    </p>
  );
}

export function CouchRow({ game }: { game: HostStatus["web_games"][number] }) {
  const stop = useHostStore((s) => s.stopWeb);
  const pause = useHostStore((s) => s.pauseStream);
  const saving = useStreamStore((s) => s.busy);
  const busy = useHostStore((s) => s.busy);
  const pong = game.couch === "pong";
  const split = game.couch === "split";
  const guests = game.split_guests?.length ?? 1;
  const target = { gameId: game.id };
  return (
    <Item
      leading={<Icon icon={pong ? Sofa : Gamepad2} size={28} />}
      title={pong ? "Doppel-Pong" : split ? "Geteiltes Bild" : "Spielfenster"}
      description={`Couch-Koop für ${guests + 1}`}
      trailing={
        <>
          {pong && <PlayButton target={target} label="Pong im Browser öffnen" />}
          <Button onClick={() => void stop(game.id)} aria-label={`${game.name} beenden`}>
            Beenden
          </Button>
        </>
      }
    >
      {pong && <OpenError target={target} />}
      {game.paused ? (
        <p role="status" className="text-sm">
          Stream pausiert. Bild, Ton und Eingaben der Gäste sind aus.
        </p>
      ) : (
        !pong && <ControllerStatus gameId={game.id} />
      )}
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button className="px-3" disabled={busy} onClick={() => void pause(game.id, !game.paused)}>
          <Icon icon={game.paused ? Play : Pause} size={16} /> {game.paused ? "Fortsetzen" : "Stream pausieren"}
        </Button>
        <CouchInvites game={game} />
      </div>
      {pong ? (
        <>
          <FpsSelect gameId={game.id} disabled={busy || saving} />
          <StreamError />
        </>
      ) : (
        <StreamSettings gameId={game.id} disabled={busy || saving} />
      )}
    </Item>
  );
}
