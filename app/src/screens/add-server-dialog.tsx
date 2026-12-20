// Server hinzufügen: Spiel aus der Liste oder eigene Ports.
import { ChevronRight, TriangleAlert } from "lucide-react";
import type { FormEvent } from "react";

import { useAppStore } from "../store/app-store";
import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";
import { ItemGroup, PressableItem } from "../ui/item";
import { Dialog, DialogActions } from "../ui/motion/dialog";
import { Notice } from "../ui/notice";
import { StatusText } from "../ui/status-text";
import { formatPorts } from "./format";

const CUSTOM = "custom";

export function AddServerDialog() {
  const open = useHostStore((s) => s.dialog === "add-server");
  const step = useHostStore((s) => s.addStep);
  const detected = useHostStore((s) => s.detected);
  const servers = useHostStore((s) => s.status?.servers);
  const formError = useHostStore((s) => s.formError);
  const busy = useHostStore((s) => s.busy);
  const closeDialog = useHostStore((s) => s.closeDialog);
  const setAddStep = useHostStore((s) => s.setAddStep);
  const addServer = useHostStore((s) => s.addServer);
  const profiles = useAppStore((s) => s.profiles);

  function onSubmitCustom(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void addServer({
      profileId: CUSTOM,
      name: String(form.get("name") ?? "").trim() || undefined,
      ports: String(form.get("ports") ?? ""),
    });
  }

  const onOpenChange = (next: boolean) => !next && closeDialog();
  const taken = new Set(servers?.map((server) => server.profile_id));

  if (step === "custom") {
    return (
      <Dialog open={open} onOpenChange={onOpenChange} title="Eigener Server" description="Für Spiele, die nicht in der Liste stehen.">
        <form className="flex flex-col gap-4" onSubmit={onSubmitCustom}>
          <Field label="Name" input={(wiring) => <Input {...wiring} name="name" placeholder="Mein Server" autoComplete="off" />} />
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
    <Dialog open={open} onOpenChange={onOpenChange} title="Server hinzufügen" description="Welches Spiel läuft auf deinem Server?">
      {formError && (
        <Notice tone="danger" icon={TriangleAlert}>
          {formError}
        </Notice>
      )}
      <ItemGroup label="Spiele">
        {profiles.map((profile) => {
          const added = taken.has(profile.id);
          return (
            <PressableItem
              key={profile.id}
              title={profile.name}
              description={added ? "schon hinzugefügt" : formatPorts(profile.ports)}
              disabled={added || busy}
              onPress={() => void addServer({ profileId: profile.id })}
              trailing={detected.includes(profile.id) ? <StatusText tone="success">läuft</StatusText> : undefined}
            />
          );
        })}
        <PressableItem
          title="Eigener Server"
          description="Ports selbst angeben"
          onPress={() => setAddStep("custom")}
          trailing={<Icon icon={ChevronRight} className="text-muted" />}
        />
      </ItemGroup>
    </Dialog>
  );
}
