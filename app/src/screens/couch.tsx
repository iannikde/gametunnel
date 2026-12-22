import { ExternalLink, Gamepad2, Info, Monitor, RefreshCw, Sofa, TriangleAlert } from "lucide-react";
import { useEffect } from "react";

import type { HostStatus } from "../requests/host";
import { useConfirm } from "../store/confirm-store";
import { useCouchStore } from "../store/couch-store";
import { useHostStore } from "../store/host-store";
import { useHttpsStore } from "../store/https-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Item } from "../ui/item";
import { DialogActions } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { OpenError, PlayButton, usePlayGame } from "./browser-play";

export function CouchIntro() {
  const change = useHostStore((s) => s.setAddStep);
  const start = useHostStore((s) => s.startCouch);
  const error = useHostStore((s) => s.formError);
  const busy = useHostStore((s) => s.busy);
  const https = useHttpsStore((s) => s.status);
  const checking = useHttpsStore((s) => s.busy);
  const refresh = useHttpsStore((s) => s.refresh);
  const play = usePlayGame();

  useEffect(() => {
    void refresh();
  }, [refresh]);

  async function pong() {
    const gameId = await start(null);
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
        <Notice icon={Info}>Für Couch-Koop mit Pong oder einem eigenen Spiel brauchst du Windows.</Notice>
      ) : (
        <>
          <div className="flex flex-col gap-2">
            <h3 className="flex items-center gap-2 font-semibold">
              <Icon icon={Sofa} /> Doppel-Pong
            </h3>
            <p className="text-sm text-muted">
              Test ohne Treiber. Schafft zusammen zwölf Ballwechsel! Du spielst links mit W und S. Rechts steuern die Pfeiltasten, bis dein
              Gast übernimmt.
            </p>
            <Button variant="action" disabled={busy || checking} onClick={() => void pong()}>
              <Icon icon={ExternalLink} size={16} /> Pong öffnen
            </Button>
          </div>
          <div className="flex flex-col gap-2 border-t border-border pt-4">
            <h3 className="flex items-center gap-2 font-semibold">
              <Icon icon={Monitor} /> Eigenes Spiel
            </h3>
            <p className="text-sm text-muted">
              Du teilst ein Spielfenster. Dein Gast spielt im Browser als zweite Person mit. Experimentell unter Windows 11 x64, ohne Ton.
            </p>
            <Button disabled={busy} onClick={() => change("window")}>
              Spielfenster auswählen
            </Button>
          </div>
        </>
      )}
      {https !== "unsupported" && <p className="text-sm text-muted">Lade danach unter „Freunde“ über die drei Punkte eine Person ein.</p>}
      <DialogActions>
        <Button disabled={busy} onClick={() => change("pick")}>
          Zurück
        </Button>
      </DialogActions>
    </>
  );
}

export function WindowSetup() {
  const options = useCouchStore((s) => s.options);
  const windowId = useCouchStore((s) => s.windowId);
  const choose = useCouchStore((s) => s.choose);
  const refresh = useCouchStore((s) => s.refresh);
  const reset = useCouchStore((s) => s.reset);
  const start = useCouchStore((s) => s.startWindow);
  const driver = useCouchStore((s) => s.openDriver);
  const loading = useCouchStore((s) => s.loading);
  const loadError = useCouchStore((s) => s.error);
  const change = useHostStore((s) => s.setAddStep);
  const busy = useHostStore((s) => s.busy);
  const formError = useHostStore((s) => s.formError);
  const confirm = useConfirm();
  const error = loadError ?? formError;

  useEffect(() => {
    void refresh();
    return reset;
  }, [refresh, reset]);

  function ask(title: string) {
    return confirm({
      title: "Virtuellen Controller starten?",
      description: `GameTunnel lädt VIIPER 0.10.1 vorübergehend herunter (ca. 15 MB) und prüft die Datei. Der virtuelle Xbox-Controller ist für alle Programme sichtbar. Dein Gast sieht „${title}“ ohne Ton und steuert den Controller, solange dieses Fenster im Vordergrund ist. Deine Spieldateien bleiben unverändert.`,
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
      {loading ? (
        <p role="status">Suche nach Spielfenstern …</p>
      ) : !options ? null : !options.supported ? (
        <Notice icon={Info}>Für ein eigenes Spielfenster brauchst du Windows 11 x64.</Notice>
      ) : !options.driver ? (
        <div className="flex flex-col gap-3">
          <h3 className="font-semibold">Einmalig den Treiber einrichten</h3>
          <p className="text-sm text-muted">
            Nur der Host braucht den Treiber usbip-win2. Lege vor der Installation einen Wiederherstellungspunkt an. Öffne auf der
            Treiberseite „Assets“ und wähle USBip-0.9.8.1-x64.exe. Starte Windows nach der Installation neu.
          </p>
          <p className="text-sm text-muted">Der Treiber bleibt installiert. Starte GameTunnel anschließend ohne Administratorrechte.</p>
          <Button variant="action" onClick={() => void driver()}>
            <Icon icon={ExternalLink} size={16} /> Treiberseite öffnen
          </Button>
        </div>
      ) : (
        <>
          <Field
            label="Dein Spielfenster"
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
                    {title}
                  </option>
                ))}
              </select>
            )}
          />
          <p className="text-sm text-muted">Das Spiel fehlt? Lass sein Fenster sichtbar und aktualisiere die Liste.</p>
          <Notice tone="warning" icon={TriangleAlert}>
            Lade nur eine vertraute Person ein. Sie sieht das gewählte Spielfenster und steuert den zweiten Controller. Wechsle zurück zu
            GameTunnel, um die Runde zu beenden.
          </Notice>
        </>
      )}
      <DialogActions>
        <Button disabled={busy} onClick={() => change("couch")}>
          Zurück
        </Button>
        {options?.supported !== false && (
          <Button disabled={busy || loading} onClick={() => void refresh()} title="Erneut prüfen" aria-label="Erneut prüfen" size="icon">
            <Icon icon={RefreshCw} />
          </Button>
        )}
        {options?.supported && options.driver && (
          <Button disabled={busy || !windowId} variant="action" onClick={() => void start(ask)}>
            Weiter
          </Button>
        )}
      </DialogActions>
    </>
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
  const pong = game.couch === "pong";
  const target = { gameId: game.id };
  return (
    <Item
      leading={<Icon icon={pong ? Sofa : Gamepad2} size={28} />}
      title={pong ? "Doppel-Pong" : "Spielfenster"}
      description="Couch-Koop · 1 Gast"
      trailing={
        <>
          {pong && <PlayButton target={target} label="Pong im Browser öffnen" />}
          <Button onClick={() => void stop(game.id)} aria-label={`${game.name} beenden`}>
            Beenden
          </Button>
        </>
      }
    >
      {pong ? <OpenError target={target} /> : <ControllerStatus gameId={game.id} />}
    </Item>
  );
}
