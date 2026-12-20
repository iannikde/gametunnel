import { Check, Copy, Info, Play } from "lucide-react";

import type { HostView, ServerView } from "../requests/friend";
import { useAppStore } from "../store/app-store";
import { matchesGame, useFriendStore } from "../store/friend-store";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Swap } from "../ui/motion/swap";
import { Notice } from "../ui/notice";
import { joinGuide } from "./join-guide";

type Selection = { host: HostView; server: ServerView };

function CopyButton({ copyKey, value, label, primary = false }: { copyKey: string; value: string; label: string; primary?: boolean }) {
  const copied = useAppStore((s) => s.copied === copyKey);
  const copy = useAppStore((s) => s.copy);
  return (
    <Button variant={primary ? "action" : "secondary"} onClick={() => void copy(copyKey, value)}>
      <Swap swapKey={copied ? "done" : "copy"}>
        <Icon icon={copied ? Check : Copy} size={16} />
        {label} {copied ? "kopiert" : "kopieren"}
      </Swap>
    </Button>
  );
}

function FactorioStart({ host, server }: Selection) {
  const launching = useFriendStore((s) => s.launching);
  const launch = useFriendStore((s) => s.launchFactorio);
  return (
    <>
      <Button variant="action" disabled={launching} onClick={() => void launch(host.id, server.id)}>
        <Icon icon={Play} size={16} />
        {launching ? "Factorio startet …" : "Factorio starten und beitreten"}
      </Button>
      <p className="text-sm text-muted">Falls das Spiel schon läuft, füge die Adresse selbst ein.</p>
    </>
  );
}

export function ServerGuide({ host, server }: Selection) {
  const guide = joinGuide(host, server);
  const key = JSON.stringify([host.id, server.id, server.profile_id, guide.address, guide.port]);
  const saved = useFriendStore((s) => s.savedGames.some((game) => matchesGame(game, host, server)));
  const setSaved = useFriendStore((s) => s.setSaved);
  const showCrossplay = useFriendStore((s) => s.crossplayKey === key);
  const setCrossplay = useFriendStore((s) => s.setCrossplay);
  const copied = useAppStore((s) => s.copied);
  const hasFactorio = useFriendStore((s) => s.hasFactorio);
  const profile = useAppStore((s) => s.profiles.find((item) => item.id === server.profile_id));
  const direct =
    hasFactorio &&
    server.status !== "offline" &&
    server.profile_id === "factorio" &&
    server.ports.length === 1 &&
    server.ports[0]?.protocol === "udp" &&
    server.ports[0].port === 34197;
  const crossplay = server.profile_id === "valheim";
  const defaultPort = profile && String(profile.ports[0]?.port) === guide.port;

  if (saved && guide.saved)
    return (
      <>
        {server.status === "offline" ? (
          <Notice icon={Info}>Der Server antwortet gerade nicht. Lass GameTunnel geöffnet. Deine Einrichtung bleibt gespeichert.</Notice>
        ) : (
          <div role="status" className="flex flex-col gap-1">
            <h4 className="text-lg font-semibold">Weiterspielen</h4>
            <p>{guide.saved} Lass GameTunnel dabei geöffnet.</p>
          </div>
        )}
        <Button onClick={() => setSaved(host, server, false)}>Erneut einrichten</Button>
      </>
    );
  if (showCrossplay && crossplay)
    return (
      <>
        <h4 className="text-lg font-semibold">Mit Beitrittscode spielen</h4>
        <p>
          Frag nach dem Beitrittscode aus Valheim. Gib ihn im Spiel unter „Spiel beitreten“ ein. Für Crossplay brauchst du GameTunnel nicht.
        </p>
        <Button onClick={() => setCrossplay(null)}>Zurück zu Steam</Button>
      </>
    );

  return (
    <>
      {server.status === "offline" && (
        <Notice icon={Info}>Der Spielserver antwortet gerade nicht. Du kannst ihn schon im Spiel einrichten.</Notice>
      )}
      {direct && <FactorioStart host={host} server={server} />}
      <div className="flex flex-col gap-1">
        <h4 className="text-sm text-muted">Im Spiel öffnen</h4>
        <p className="font-semibold">{guide.path}</p>
        {guide.note && <p className="text-sm text-muted">{guide.note}</p>}
        {crossplay && (
          <Button variant="ghost" onClick={() => setCrossplay(key)}>
            Mit Crossplay spielen
          </Button>
        )}
      </div>
      <div className="flex flex-col gap-1.5">
        <CopyButton copyKey={key} label="Adresse" value={guide.address} primary={!direct} />
        <p role="status" className="text-center text-sm text-muted">
          {copied === key + "-port" ? (
            "Port kopiert. In „Port“ einfügen."
          ) : copied === key + "-both" ? (
            "Adresse mit Port kopiert."
          ) : (
            <>
              {copied === key ? "Kopiert. Jetzt mit" : "Mit"} Strg + V in „{guide.field}“ einfügen.
            </>
          )}
        </p>
      </div>
      {guide.port && (
        <div className="flex items-center justify-between gap-2">
          <p className="text-sm text-muted">
            {defaultPort ? "Den voreingestellten Port kannst du übernehmen." : "Erst die Adresse einfügen, dann den Port."}
          </p>
          <CopyButton copyKey={key + "-port"} label="Port" value={guide.port} />
        </div>
      )}
      {guide.combined && <CopyButton copyKey={key + "-both"} label="Adresse mit Port" value={guide.combined} />}
      {guide.saved && (
        <div className="flex items-center justify-between gap-2 border-t border-border pt-2">
          <span className="text-sm text-muted">Schon im Spiel gespeichert?</span>
          <Button variant="ghost" className="px-2" onClick={() => setSaved(host, server, true)}>
            Ja, merken
          </Button>
        </div>
      )}
    </>
  );
}
