// Server hinzufügen: Spiel aus der Liste oder eigene Ports.
import { ChevronRight, Globe, Sofa, TriangleAlert } from "lucide-react";
import type { FormEvent } from "react";

import type { NewServer } from "../requests/host";
import { useAppStore } from "../store/app-store";
import { useCouchStore } from "../store/couch-store";
import { useHostStore } from "../store/host-store";
import { usePongStore } from "../store/pong-store";
import { useSplitStore } from "../store/split-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { GameIcon } from "../ui/game-icon";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";
import { ItemGroup, PressableItem } from "../ui/item";
import { Dialog, DialogActions } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { StatusText } from "../ui/status-text";
import { CouchIntro, WindowSetup } from "./couch";
import { WebGameForm } from "./host-web";

const CUSTOM = "custom";

export function AddServerDialog({ onAdd }: { onAdd: (server: NewServer, label: string) => void }) {
  const open = useHostStore((s) => s.dialog === "add-server");
  const step = useHostStore((s) => s.addStep);
  const split = useSplitStore((s) => (s.preview ? "Bereiche markieren" : s.selection ? "Bild aufteilen" : null));
  const driverRequired = useCouchStore((s) => s.installingDriver || (s.options?.supported && !s.options.driver));
  const detected = useHostStore((s) => s.detected);
  const servers = useHostStore((s) => s.status?.servers);
  const couchActive = useHostStore((s) => s.status?.web_games.some((game) => game.couch));
  const pong = usePongStore((s) => s.enabled);
  const formError = useHostStore((s) => s.formError);
  const busy = useHostStore((s) => s.busy);
  const closeDialog = useHostStore((s) => s.closeDialog);
  const setAddStep = useHostStore((s) => s.setAddStep);
  const profiles = useAppStore((s) => s.profiles);

  function onSubmitCustom(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    const name = String(form.get("name") ?? "").trim();
    onAdd({ profileId: CUSTOM, name: name || undefined, ports: String(form.get("ports") ?? "") }, name || "Eigener Server");
  }

  const onOpenChange = (next: boolean) => !next && closeDialog();
  const taken = new Set(servers?.map((server) => server.profile_id));

  if (step === "couch") {
    return (
      <Dialog open={open} onOpenChange={onOpenChange} title="Couch-Koop">
        <CouchIntro />
      </Dialog>
    );
  }

  if (step === "window") {
    return (
      <Dialog
        open={open}
        onOpenChange={onOpenChange}
        title={split ?? (driverRequired ? "Virtueller Controller" : "Spielfenster auswählen")}
        description={
          split || driverRequired ? undefined : "Starte euer Spiel mit lokalem Koop im Fenstermodus, zum Beispiel LEGO Marvel Super Heroes."
        }
      >
        <WindowSetup />
      </Dialog>
    );
  }

  if (step === "web") {
    return (
      <Dialog
        open={open}
        onOpenChange={onOpenChange}
        title="Browser-Spiel hinzufügen"
        description="Starte das Spiel auf diesem PC, zum Beispiel mit npm run dev. Halte den Server beim Spielen geöffnet."
      >
        <WebGameForm />
      </Dialog>
    );
  }

  if (step === "custom") {
    return (
      <Dialog open={open} onOpenChange={onOpenChange} title="Eigener Server" description="Für Spiele, die nicht in der Liste stehen.">
        <form className="flex flex-col gap-4" onSubmit={onSubmitCustom}>
          <Field
            label="Name"
            input={(wiring) => <Input {...wiring} name="name" placeholder="Mein Server" maxLength={32} autoComplete="off" />}
          />
          <Field
            label="Ports"
            description="Wie in der Anleitung des Spiels, z. B. tcp:25565 oder udp:2456-2457. Mehrere mit Komma."
            error={formError}
            input={(wiring) => (
              <Input {...wiring} name="ports" placeholder="udp:7777, tcp:7777" autoComplete="off" spellCheck={false} required />
            )}
          />
          <DialogActions>
            <Button onClick={() => setAddStep("pick")}>Zurück</Button>
            <Button type="submit" variant="action" disabled={busy}>
              Hinzufügen
            </Button>
          </DialogActions>
        </form>
      </Dialog>
    );
  }

  return (
    <Dialog
      open={open}
      onOpenChange={onOpenChange}
      title="Spiel auswählen"
      description="GameTunnel übernimmt die Standardeinstellungen für dein Spiel."
    >
      {formError && (
        <Notice tone="danger" icon={TriangleAlert}>
          {formError}
        </Notice>
      )}
      <ItemGroup label="Spiele">
        <PressableItem
          title="Browser-Spiel"
          leading={<Icon icon={Globe} size={32} />}
          description="Lokal starten, per HTTPS spielen"
          disabled={busy}
          onPress={() => setAddStep("web")}
          trailing={<Icon icon={ChevronRight} className="text-muted" />}
        />
        <PressableItem
          title="Couch-Koop"
          leading={<Icon icon={Sofa} size={32} />}
          description={
            couchActive ? "Runde läuft bereits" : pong ? "Pong testen oder Spielfenster teilen" : "Spielfenster teilen oder Bild aufteilen"
          }
          disabled={busy || couchActive}
          onPress={() => setAddStep("couch")}
          trailing={<Icon icon={ChevronRight} className="text-muted" />}
        />
        {profiles.map((profile) => {
          const added = taken.has(profile.id);
          return (
            <PressableItem
              key={profile.id}
              leading={<GameIcon profileId={profile.id} size={36} />}
              title={profile.name}
              description={added ? "Bereits hinzugefügt" : profile.id === "valheim" ? "Nur ohne Crossplay" : undefined}
              disabled={added || busy}
              onPress={() => onAdd({ profileId: profile.id }, profile.name)}
              trailing={!added && detected.includes(profile.id) ? <StatusText tone="success">erkannt</StatusText> : undefined}
            />
          );
        })}
        <PressableItem
          title="Eigener Server"
          leading={<GameIcon profileId={CUSTOM} size={36} />}
          description="Andere Spiele oder eigene Ports"
          disabled={busy}
          onPress={() => setAddStep("custom")}
          trailing={<Icon icon={ChevronRight} className="text-muted" />}
        />
      </ItemGroup>
    </Dialog>
  );
}
