import { Download, ExternalLink, Gamepad2, Info, Monitor, RefreshCw, RotateCw, Sofa, TriangleAlert } from "lucide-react";
import { useEffect, useId } from "react";

import type { StreamFps, StreamResolution } from "../requests/couch";
import type { HostStatus } from "../requests/host";
import { useConfirm } from "../store/confirm-store";
import { useCouchStore } from "../store/couch-store";
import { useHostStore } from "../store/host-store";
import { useHttpsStore } from "../store/https-store";
import { usePongStore } from "../store/pong-store";
import { useSelfInviteStore } from "../store/self-invite-store";
import { eligibleGuest } from "../store/split-layout";
import { useSplitStore } from "../store/split-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Item } from "../ui/item";
import { DialogActions } from "../ui/motion/dialog";
import { Switch } from "../ui/switch";
import { Notice } from "../ui/notice";
import { OpenError, PlayButton, usePlayGame } from "./browser-play";
import { CouchInvites } from "./host-web";
import { SplitSetup } from "./split-setup";

export function CouchIntro() {
  const pongEnabled = usePongStore((s) => s.enabled);
  const change = useHostStore((s) => s.setAddStep);
  const start = useHostStore((s) => s.startCouch);
  const fps = useCouchStore((s) => s.fps);
  const setFps = useCouchStore((s) => s.setFps);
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
    const gameId = await start(null, false, "p1080", fps);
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
                <FpsSelect value={fps} disabled={busy} onChange={setFps} />
                <Button className="flex-1" variant="action" disabled={busy || checking} onClick={() => void pong()}>
                  <Icon icon={ExternalLink} size={16} /> Pong öffnen
                </Button>
              </div>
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

const resolutionLabels: Record<StreamResolution, string> = {
  p1080: "1080p · Full HD",
  p720: "720p · HD",
  p540: "540p",
  p360: "360p",
  auto: "Automatisch",
};

const fpsLabels: Record<StreamFps, string> = { "15": "15 FPS", "30": "30 FPS", "60": "60 FPS" };

function StreamSelect<T extends string>({
  name,
  label,
  value,
  options,
  disabled,
  onChange,
}: {
  name: string;
  label: string;
  value: T;
  options: Record<T, string>;
  disabled: boolean;
  onChange: (value: T) => void;
}) {
  return (
    <Field
      label={label}
      input={(wiring) => (
        <select
          {...wiring}
          name={name}
          disabled={disabled}
          value={value}
          className="h-11 w-full min-w-0 rounded-sm border border-border-control bg-surface px-3 text-sm"
          onChange={(event) => onChange(event.target.value as T)}
        >
          {Object.keys(options).map((key) => (
            <option key={key} value={key}>
              {options[key as T]}
            </option>
          ))}
        </select>
      )}
    />
  );
}

function FpsSelect({ value, disabled, onChange }: { value: StreamFps; disabled: boolean; onChange: (value: StreamFps) => void }) {
  return <StreamSelect name="fps" label="Max. Bildrate" value={value} options={fpsLabels} disabled={disabled} onChange={onChange} />;
}

function StreamSettings({
  resolution,
  fps,
  disabled,
  onResolution,
  onFps,
}: {
  resolution: StreamResolution;
  fps?: StreamFps;
  disabled: boolean;
  onResolution: (value: StreamResolution) => void;
  onFps: (value: StreamFps) => void;
}) {
  return (
    <div className="flex items-end gap-3">
      <div className="min-w-0 flex-1">
        <StreamSelect
          name="resolution"
          label="Auflösung"
          value={resolution}
          options={resolutionLabels}
          disabled={disabled}
          onChange={onResolution}
        />
      </div>
      {fps && <FpsSelect value={fps} disabled={disabled} onChange={onFps} />}
    </div>
  );
}

export function WindowSetup() {
  const options = useCouchStore((s) => s.options);
  const windowId = useCouchStore((s) => s.windowId);
  const audioId = useId();
  const resolution = useCouchStore((s) => s.resolution);
  const fps = useCouchStore((s) => s.fps);
  const setFps = useCouchStore((s) => s.setFps);
  const setResolution = useCouchStore((s) => s.setResolution);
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

  if (split) return <SplitSetup />;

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
            <StreamSettings resolution={resolution} fps={fps} disabled={busy} onResolution={setResolution} onFps={setFps} />
            {resolution === "auto" && <p className="text-xs text-muted">Die Auflösung passt sich je Gast an.</p>}
            <div className="flex items-center justify-between gap-3">
              <label htmlFor={audioId} className="flex min-h-11 flex-1 items-center text-sm font-medium">
                Spielton teilen
              </label>
              <Switch id={audioId} label="Spielton teilen" checked={shareAudio} onCheckedChange={setAudio} disabled={busy || !windowId} />
            </div>
          </div>
          <div className="flex flex-col gap-1">
            <Button disabled={busy || !windowId} variant="action" onClick={() => void start(ask)}>
              Ganzes Fenster teilen
            </Button>
            <p className="text-sm text-muted">Ein Gast sieht das ganze Spiel.</p>
          </div>
          <div className="flex flex-col gap-1">
            <Button disabled={busy || !windowId} onClick={begin}>
              Bild aufteilen
            </Button>
            <p className="text-sm text-muted">Bis zu 3 Gäste mit Ausschnitt oder ganzem Bild.</p>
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
  const changeResolution = useHostStore((s) => s.changeResolution);
  const changeFps = useHostStore((s) => s.changeFps);
  const busy = useHostStore((s) => s.busy);
  const pong = game.couch === "pong";
  const split = game.couch === "split";
  const guests = game.split_guests?.length ?? 1;
  const target = { gameId: game.id };
  const setFps = (value: StreamFps) => void changeFps(game.id, value);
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
      <div className="flex items-end justify-between gap-2">
        {pong && game.fps && <FpsSelect value={game.fps} disabled={busy} onChange={setFps} />}
        {!pong && (
          <div className="self-center">
            <ControllerStatus gameId={game.id} />
          </div>
        )}
        <CouchInvites game={game} />
      </div>
      {game.resolution && (
        <StreamSettings
          resolution={game.resolution}
          fps={game.fps}
          disabled={busy}
          onResolution={(value) => void changeResolution(game.id, value)}
          onFps={setFps}
        />
      )}
    </Item>
  );
}
