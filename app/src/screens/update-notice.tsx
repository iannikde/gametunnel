// Derselbe Update-Hinweis in der App und bei der manuellen Suche.
import { useId } from "react";

import type { UpdateInfo } from "../requests/update";
import { useAppStore } from "../store/app-store";
import { useConfirm } from "../store/confirm-store";
import { useCouchStore } from "../store/couch-store";
import { useUpdateStore } from "../store/update-store";
import { Button } from "../ui/button";
import { Switch } from "../ui/switch";

const EXPERIMENTAL_LABEL = "Experimentelle Updates erhalten";

export function UpdateNotice() {
  const available = useUpdateStore((s) => s.available);
  const settings = useAppStore((s) => s.settingsOpen);
  if (!available || settings) return null;
  return (
    <div className="pb-3 text-sm">
      <UpdateOffer info={available} />
    </div>
  );
}

export function UpdateSettings({ version }: { version?: string }) {
  const switchId = useId();
  const enabled = useUpdateStore((s) => s.enabled);
  const experimental = useUpdateStore((s) => s.experimental);
  const setExperimental = useUpdateStore((s) => s.setExperimental);
  const experimentalUnavailable = useUpdateStore((s) => s.experimentalUnavailable);
  const stable = useUpdateStore((s) => s.stable);
  const available = useUpdateStore((s) => s.available);
  const phase = useUpdateStore((s) => s.phase);
  const check = useUpdateStore((s) => s.check);
  const error = useUpdateStore((s) => s.error);
  const busy = phase !== "idle" && phase !== "current";

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-2">
        <p className="min-w-0 font-medium wrap-anywhere">
          GameTunnel <span className="inline-block max-w-full">{phase === "installed" ? available?.version : version}</span>
        </p>
        {enabled && phase !== "installed" && (
          <Button onClick={() => void check()} disabled={busy}>
            {phase === "checking" ? "Suche läuft …" : "Nach Updates suchen"}
          </Button>
        )}
      </div>
      {enabled && (
        <div className="flex items-center gap-2">
          <label htmlFor={switchId} className="flex min-h-11 flex-1 items-center">
            {EXPERIMENTAL_LABEL}
          </label>
          <Switch
            id={switchId}
            label={EXPERIMENTAL_LABEL}
            checked={experimental === true}
            disabled={busy || experimental === null}
            onCheckedChange={(checked) => void setExperimental(checked)}
          />
        </div>
      )}
      {phase === "current" && stable && (
        <p role="status" className="text-muted">
          {version === stable ? `${stable} ist die aktuelle Version.` : `${stable} ist die aktuelle stabile Version.`}
          {!experimental && version !== stable && " Du erhältst wieder Updates, sobald eine neuere stabile Version erscheint."}
        </p>
      )}
      {experimentalUnavailable && (
        <p role="status" className="text-muted">
          Nur stabile Updates geprüft. Versuche die Suche nach experimentellen Updates später erneut.
        </p>
      )}
      {!available && error && (
        <p role="alert" className="wrap-anywhere text-danger">
          {error}
        </p>
      )}
      {available && <UpdateOffer info={available} />}
      {available?.notes && (
        <details>
          <summary className="py-2">Was ist neu in {available.version}?</summary>
          <p className="max-h-32 overflow-y-auto whitespace-pre-wrap wrap-anywhere text-muted select-text">{available.notes}</p>
        </details>
      )}
    </div>
  );
}

function UpdateOffer({ info }: { info: UpdateInfo }) {
  const installingDriver = useCouchStore((s) => s.installingDriver);
  const phase = useUpdateStore((s) => s.phase);
  const install = useUpdateStore((s) => s.install);
  const postpone = useUpdateStore((s) => s.postpone);
  const error = useUpdateStore((s) => s.error);
  const confirm = useConfirm();

  function confirmUpdate(update: UpdateInfo, connections: boolean) {
    const warnings = [];
    if (update.experimental) {
      warnings.push(
        "Diese experimentelle Version kann abstürzen. Sie bleibt installiert, auch wenn du experimentelle Updates wieder ausschaltest.",
      );
    }
    if (update.major) {
      warnings.push(
        "Danach kannst du nicht mehr mit Freunden spielen, die noch eine ältere Hauptversion nutzen. Wechselt am besten gemeinsam.",
      );
    }
    if (connections) warnings.push("Der Neustart trennt alle laufenden Verbindungen. Speichere vorher deinen Spielstand.");
    return confirm({
      title: `GameTunnel ${update.version} installieren?`,
      description: warnings.join(" "),
      confirmLabel: "Jetzt aktualisieren",
    });
  }

  if (phase === "installing") return <UpdateProgress />;
  if (phase === "installed") return <p role="status">Update installiert.</p>;

  return (
    <div className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center gap-1">
        <p role="status" className={info.experimental ? "w-full font-medium wrap-anywhere" : "min-w-24 flex-1 font-medium wrap-anywhere"}>
          {info.experimental ? "Experimentelles Update" : info.major ? "Hauptversion" : "Update"} {info.version}
        </p>
        <div className="ml-auto flex gap-1">
          <Button variant="ghost" disabled={phase !== "idle"} onClick={postpone}>
            Später
          </Button>
          <Button disabled={phase !== "idle" || installingDriver} onClick={() => void install(info.version, confirmUpdate)}>
            Jetzt aktualisieren
          </Button>
        </div>
      </div>
      {installingDriver && <p className="text-muted">Warte, bis der Controller eingerichtet ist.</p>}
      {error && (
        <p role="alert" className="wrap-anywhere text-danger">
          {error}
        </p>
      )}
    </div>
  );
}

function UpdateProgress() {
  const progress = useUpdateStore((s) => s.progress);
  return (
    <div className="flex flex-col gap-1">
      <div className="flex justify-between gap-2">
        <p role="status">
          {progress === 100 ? "Update wird installiert. GameTunnel startet danach neu." : "Update wird heruntergeladen …"}
        </p>
        {progress !== null && (
          <span className="tabular-nums" aria-hidden>
            {progress} %
          </span>
        )}
      </div>
      <progress aria-label="Update herunterladen" className="h-2 w-full accent-action" max={100} value={progress ?? undefined} />
    </div>
  );
}
