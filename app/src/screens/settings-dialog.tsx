// Einstellungen: Name, Adresse der Spielserver, Ordner mit relays.toml.
import { FolderOpen } from "lucide-react";
import type { FormEvent } from "react";

import { useAppStore } from "../store/app-store";
import { useHostStore } from "../store/host-store";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";
import { Dialog, DialogActions, DialogClose } from "../ui/motion/dialog";
import { HttpsSettings } from "./browser-play";
import { UpdateSettings } from "./update-notice";

export function SettingsDialog() {
  const open = useAppStore((s) => s.settingsOpen);
  const error = useAppStore((s) => s.settingsError);
  const info = useAppStore((s) => s.info);
  const setOpen = useAppStore((s) => s.setSettingsOpen);
  const saveSettings = useAppStore((s) => s.saveSettings);
  const openConfigDir = useAppStore((s) => s.openConfigDir);
  const host = useHostStore((s) => s.status);

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    void saveSettings(String(form.get("name") ?? ""), String(form.get("target") ?? ""));
  }

  const autoIp = host && !host.target_ip_fixed ? host.target_ip : null;

  return (
    <Dialog open={open} onOpenChange={setOpen} title="Einstellungen">
      <form className="flex flex-col gap-4" onSubmit={onSubmit}>
        <Field
          label="Dein Name"
          description="So sehen dich Freunde und Hosts."
          input={(wiring) => <Input {...wiring} name="name" defaultValue={host?.name ?? ""} autoComplete="off" required />}
        />
        <Field
          label="Adresse der Spielserver"
          description={
            autoIp
              ? `Leer lassen, wenn die Server auf diesem PC laufen (${autoIp}). Sonst die Adresse des PCs im Heimnetz.`
              : "Leer lassen, wenn die Server auf diesem PC laufen. Sonst die Adresse des PCs im Heimnetz."
          }
          error={error}
          input={(wiring) => (
            <Input
              {...wiring}
              name="target"
              defaultValue={host?.target_ip_fixed ? (host.target_ip ?? "") : ""}
              placeholder={autoIp ?? "192.168.178.50"}
              autoComplete="off"
              spellCheck={false}
            />
          )}
        />
        <DialogActions>
          <DialogClose>Abbrechen</DialogClose>
          <Button type="submit" variant="action">
            Speichern
          </Button>
        </DialogActions>
      </form>

      <HttpsSettings />
      <div className="flex flex-col gap-3 border-t border-border pt-4 text-sm">
        <UpdateSettings version={info?.version} />
        <div className="flex items-center justify-between gap-3">
          <p className="text-muted">Relays und Einstellungsdateien</p>
          <Button onClick={() => void openConfigDir()}>
            <Icon icon={FolderOpen} size={16} />
            Ordner öffnen
          </Button>
        </div>
        {info?.id && (
          <div className="flex flex-col gap-1">
            <p className="text-muted">Deine vollständige ID</p>
            <Code className="text-xs break-all">{info.id}</Code>
          </div>
        )}
        <p className="text-xs text-muted">Schließen lässt GameTunnel im Infobereich weiterlaufen. Beenden über das Symbol dort.</p>
      </div>
    </Dialog>
  );
}
