// Einstellungen: Name, Adresse der Spielserver, Ordner mit relays.toml.
import { FolderOpen } from "lucide-react";
import { useId, type FormEvent } from "react";
import { useStore, type StoreApi } from "zustand";

import { useAppStore } from "../store/app-store";
import { useDisplayStore } from "../store/display-store";
import { useHostStore } from "../store/host-store";
import { usePongStore } from "../store/pong-store";
import { useSelfInviteStore } from "../store/self-invite-store";
import type { PreferenceState } from "../store/preference-store";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Input } from "../ui/input";
import { Dialog, DialogActions, DialogClose } from "../ui/motion/dialog";
import { Switch } from "../ui/switch";
import { HttpsSettings } from "./browser-play";
import { RelaySettings } from "./relay-settings";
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
        <PreferenceSwitch label="Versionen anderer anzeigen" store={useDisplayStore} />
        <RelaySettings />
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
        <PreferenceSwitch label="Pong" store={usePongStore} />
        <PreferenceSwitch label="Mich selbst einladen" store={useSelfInviteStore} />
      </div>
    </Dialog>
  );
}

function PreferenceSwitch<T extends PreferenceState>({ label, store }: { label: string; store: StoreApi<T> }) {
  const id = useId();
  const enabled = useStore(store, (s) => s.enabled);
  const busy = useStore(store, (s) => s.busy);
  const error = useStore(store, (s) => s.error);
  const change = useStore(store, (s) => s.change);
  return (
    <div className="border-t border-border pt-2">
      <div className="flex items-center justify-between gap-3">
        <label htmlFor={id} className="flex min-h-11 flex-1 items-center">
          {label}
        </label>
        <Switch id={id} label={label} checked={enabled} disabled={busy} onCheckedChange={(value) => void change(value)} />
      </div>
      {error && (
        <p role="alert" className="text-danger">
          {error}
        </p>
      )}
    </div>
  );
}
