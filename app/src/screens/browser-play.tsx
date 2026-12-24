import { ExternalLink, Info, LockKeyhole, TriangleAlert } from "lucide-react";
import { useEffect } from "react";

import { useAppStore } from "../store/app-store";
import { useConfirm, type ConfirmOptions } from "../store/confirm-store";
import { sameTarget, useHttpsStore, type HttpsAction, type WebTarget } from "../store/https-store";
import { Button } from "../ui/button";
import { Icon } from "../ui/icon";
import { Notice } from "../ui/notice";

const HELP = {
  ready: "Das Zertifikat für lokale Browser-Spiele ist eingerichtet.",
  renew: "Erneuere das Zertifikat, um Browser-Spiele wieder per HTTPS zu öffnen. Du kannst es auch entfernen.",
  missing: "Zum Öffnen von Browser-Spielen unter Windows nötig. Hosten geht ohne Zertifikat.",
  unsupported: "Zum Öffnen von Browser-Spielen brauchst du Windows. Hosten geht auch hier.",
};

const CONFIRM: Record<HttpsAction, ConfirmOptions> = {
  install: {
    title: "Lokales HTTPS einrichten?",
    description:
      "GameTunnel fügt deinem Windows-Benutzerkonto ein vertrauenswürdiges Zertifikat für lokale GameTunnel-Spieladressen hinzu. Bestätige die Windows-Abfrage nur, wenn du das möchtest. In den Einstellungen kannst du das Zertifikat wieder entfernen.",
    confirmLabel: "Einrichten",
  },
  renew: {
    title: "Zertifikat erneuern?",
    description:
      "GameTunnel ersetzt das bisherige Zertifikat in deinem Windows-Benutzerkonto durch ein neues für lokale Spieladressen. Du kannst es in den Einstellungen wieder entfernen.",
    confirmLabel: "Erneuern",
  },
  remove: {
    title: "Zertifikat entfernen?",
    description:
      "GameTunnel beendet alle lokalen HTTPS-Verbindungen zu Browser-Spielen. Beim nächsten Öffnen musst du HTTPS erneut einrichten.",
    confirmLabel: "Entfernen",
    tone: "danger",
  },
};

export function HttpsSettings() {
  const confirm = useConfirm();
  const status = useHttpsStore((s) => s.status);
  const busy = useHttpsStore((s) => s.busy);
  const error = useHttpsStore((s) => s.error);
  const refresh = useHttpsStore((s) => s.refresh);
  const configure = useHttpsStore((s) => s.configure);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  function change(action: HttpsAction) {
    void configure(action, (choice) => confirm(CONFIRM[choice]));
  }

  return (
    <section className="flex flex-col gap-2 border-t border-border pt-4 text-sm">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="flex items-center gap-2 font-medium">
          <Icon icon={LockKeyhole} size={16} />
          Lokales HTTPS
        </h3>
        {status === null && (
          <Button disabled={busy} onClick={() => void refresh()}>
            Prüfen
          </Button>
        )}
        {status === "missing" && (
          <Button disabled={busy} onClick={() => change("install")}>
            Einrichten
          </Button>
        )}
        {status === "ready" && (
          <Button disabled={busy} onClick={() => change("remove")}>
            Entfernen
          </Button>
        )}
      </div>
      {status && <p className="text-muted">{HELP[status]}</p>}
      {status === "renew" && (
        <div className="flex flex-wrap justify-end gap-2">
          <Button variant="ghost" disabled={busy} onClick={() => change("remove")}>
            Entfernen
          </Button>
          <Button disabled={busy} onClick={() => change("renew")}>
            Erneuern
          </Button>
        </div>
      )}
      {error && (
        <Notice tone="danger" icon={TriangleAlert}>
          {error}
        </Notice>
      )}
    </section>
  );
}

export function usePlayGame() {
  const play = useHttpsStore((s) => s.play);
  const confirm = useConfirm();
  const setTab = useAppStore((s) => s.setTab);
  return async (target: WebTarget, acceptSelf?: () => Promise<boolean>) => {
    const opened = await play(target, (action) => confirm(CONFIRM[action]), acceptSelf);
    if (opened && "inviteId" in target) setTab("join");
    return opened;
  };
}

export function PlayButton({ target, label, primary }: { target: WebTarget; label: string; primary?: boolean }) {
  const play = usePlayGame();
  const unsupported = useHttpsStore((s) => s.status === "unsupported");
  const busy = useHttpsStore((s) => s.busy);
  if (unsupported) return null;
  if ("gameId" in target) {
    return (
      <Button variant="ghost" size="icon" title="Im Browser öffnen" aria-label={label} disabled={busy} onClick={() => void play(target)}>
        <Icon icon={ExternalLink} />
      </Button>
    );
  }
  return (
    <Button variant={primary ? "action" : "secondary"} disabled={busy} aria-label={label} onClick={() => void play(target)}>
      <Icon icon={ExternalLink} size={16} />
      {primary ? "Annehmen" : "Öffnen"}
    </Button>
  );
}

export function OpenError({ target }: { target: WebTarget }) {
  const unsupported = useHttpsStore((s) => s.status === "unsupported");
  const failed = useHttpsStore((s) => s.failed);
  const error = useHttpsStore((s) => s.error);
  if (unsupported) return <Notice icon={Info}>{HELP.unsupported}</Notice>;
  if (!error || !sameTarget(failed, target)) return null;
  return (
    <Notice tone="danger" icon={TriangleAlert}>
      {error}
    </Notice>
  );
}
