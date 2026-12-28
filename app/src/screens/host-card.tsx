import { ChevronDown, Info, KeyRound, TriangleAlert, UserMinus } from "lucide-react";
import type { FormEvent } from "react";

import type { HostView, ServerView } from "../requests/friend";
import { useConfirm } from "../store/confirm-store";
import { selectedServer, useFriendStore } from "../store/friend-store";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { Field } from "../ui/field";
import { GameIcon } from "../ui/game-icon";
import { Icon } from "../ui/icon";
import { Notice } from "../ui/notice";
import { formatPath, formatPorts, passwordReason } from "./format";
import { InvitedGames } from "./join-web";
import { PasswordInput } from "./password-input";
import { ServerGuide } from "./server-guide";

type HostProps = { host: HostView; name: string };

export function HostCard({ host, name }: HostProps) {
  const serverId = useFriendStore((s) => s.serverIds[host.id]);
  const server = host.state.kind === "online" ? selectedServer(host.servers, serverId) : undefined;
  const state = host.state;
  return (
    <article aria-label={name} className="flex flex-col gap-3">
      {state.kind === "needs_password" && <Login host={host} name={name} reason={state.reason} />}
      {(state.kind === "offline" || state.kind === "blocked") && (
        <Notice tone={state.kind === "blocked" ? "danger" : "muted"} icon={TriangleAlert}>
          {state.reason}. {state.kind === "offline" && "GameTunnel versucht es weiter."}
        </Notice>
      )}
      {state.kind === "present" && (
        <Notice icon={Info}>{name} ist online, hostet aber gerade nicht. Sobald es losgeht, erscheinen die Spiele hier von selbst.</Notice>
      )}
      {state.kind === "online" && host.web_invites.length > 0 && <InvitedGames host={host} />}
      {state.kind === "online" && !server && !host.web_invites.length && (
        <Notice icon={Info}>
          Noch kein Spiel freigegeben. Lass GameTunnel geöffnet, bis {name} einen Server hinzufügt oder dich einlädt.
        </Notice>
      )}
      {server && (
        <div className="flex flex-col rounded-md border border-border bg-surface">
          <GameChoice host={host} server={server} />
          <div className="flex flex-col gap-3 border-t border-border p-4">
            {server.conflicts.length ? (
              <Notice tone="warning" icon={TriangleAlert}>
                Diese Verbindung ist belegt. Beende einen eigenen Server für dieses Spiel oder trenne die andere Verbindung. Öffne
                GameTunnel danach erneut.
              </Notice>
            ) : (
              <ServerGuide host={host} server={server} />
            )}
          </div>
        </div>
      )}
      <ConnectionDetails host={host} name={name} server={server} />
    </article>
  );
}

function Login({ host, name, reason }: HostProps & { reason: string }) {
  const passwordError = useFriendStore((s) => s.passwordErrors[host.id]);
  const busy = useFriendStore((s) => s.busy);
  const submitPassword = useFriendStore((s) => s.submitPassword);
  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void submitPassword(host.id, String(new FormData(event.currentTarget).get("password") ?? ""));
  }
  return (
    <form className="flex flex-col gap-3 rounded-md border border-border bg-surface p-4" onSubmit={onSubmit}>
      <Field
        label="Passwort"
        description={name === "Neuer Kontakt" ? "Frag die Person, die dich eingeladen hat." : `Das Passwort bekommst du von ${name}.`}
        error={passwordError ?? passwordReason(reason)}
        input={(wiring) => <PasswordInput {...wiring} autoComplete="current-password" required />}
      />
      <Button type="submit" variant="action" disabled={busy}>
        <Icon icon={KeyRound} size={16} />
        Verbinden
      </Button>
    </form>
  );
}

function GameChoice({ host, server }: { host: HostView; server: ServerView }) {
  const selectServer = useFriendStore((s) => s.selectServer);
  const multiple = host.servers.length > 1;
  return (
    <div className="relative flex items-center gap-3 rounded-md px-4 py-3 has-focus-visible:outline-2">
      <GameIcon profileId={server.profile_id} />
      <div className="min-w-0 flex-1">
        {multiple && <p className="text-xs text-muted">Spiel wählen</p>}
        <h3 className="truncate text-xl font-semibold">{server.name}</h3>
      </div>
      {multiple && (
        <>
          <Icon icon={ChevronDown} className="text-muted" />
          <select
            aria-label="Spiel wählen"
            className="absolute inset-0 w-full cursor-pointer opacity-0"
            value={server.id}
            onChange={(event) => selectServer(host.id, event.target.value)}
          >
            {host.servers.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
                {s.conflicts.length ? " · belegt" : s.status === "offline" ? " · offline" : ""}
              </option>
            ))}
          </select>
        </>
      )}
    </div>
  );
}

function ConnectionDetails({ host, name, server }: HostProps & { server: ServerView | undefined }) {
  const removeHost = useFriendStore((s) => s.removeHost);
  const confirm = useConfirm();
  async function askRemove() {
    const ok = await confirm({
      title: `„${name}“ entfernen?`,
      description:
        "Du verlässt alle Spiele dieser Person. Wenn dies euer letzter Kontakt ist, wird der Chat auf deinem PC gelöscht. Für die Rückkehr brauchst du die Einladung und eventuell das Passwort.",
      confirmLabel: "Entfernen",
      tone: "danger",
    });
    if (ok) await removeHost(host.id);
  }
  return (
    <details className="px-1 text-sm text-muted">
      <summary className="cursor-pointer py-2">Verbindungsdetails</summary>
      <div className="flex flex-col items-start gap-2 wrap-anywhere">
        {server && (
          <>
            <p>
              Adresse <Code>{host.loopback}</Code>
            </p>
            <p>
              Ports <Code>{formatPorts(server.ports)}</Code>
            </p>
            {server.conflicts.map((conflict) => (
              <p key={conflict} className="text-warning">
                {conflict}
              </p>
            ))}
            {host.loopback_fallback && <p>Auf diesem System kann nur eine Verbindung pro Spiel gleichzeitig laufen.</p>}
          </>
        )}
        {host.path && <p>Verbindung {formatPath(host.path)}</p>}
        <p>
          ID <Code>{host.id}</Code>
        </p>
        <Button onClick={() => void askRemove()}>
          <Icon icon={UserMinus} size={16} />
          Verbindung entfernen
        </Button>
      </div>
    </details>
  );
}
