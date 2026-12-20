// Ein Host mit Zustand, Servern und Adressen. Zustandslos: alles über Props.
import { Check, Copy, Info, KeyRound, TriangleAlert, X } from "lucide-react";
import type { FormEvent } from "react";

import type { HostView } from "../requests/generated/HostView";
import type { ServerView } from "../requests/generated/ServerView";
import { Button } from "../ui/button";
import { Code } from "../ui/code";
import { Field } from "../ui/field";
import { Icon } from "../ui/icon";
import { Swap } from "../ui/motion/swap";
import { Notice } from "../ui/notice";
import { StatusText } from "../ui/status-text";
import { formatPath, passwordReason, serverStatus, sessionStatus } from "./format";
import { PasswordInput } from "./password-input";

interface HostCardProps {
  host: HostView;
  /** Schlüssel des zuletzt kopierten Elements ("<host>/<server>"). */
  copiedKey: string | null;
  passwordError: string | null;
  busy: boolean;
  onCopy: (server: ServerView) => void;
  onSubmitPassword: (password: string) => void;
  onRemove: () => void;
}

export function HostCard({ host, copiedKey, passwordError, busy, onCopy, onSubmitPassword, onRemove }: HostCardProps) {
  const state = sessionStatus(host.state);
  const path = host.state.kind === "online" ? formatPath(host.path) : null;

  function onSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmitPassword(String(new FormData(event.currentTarget).get("password") ?? ""));
  }

  return (
    <article aria-label={host.name} className="flex flex-col rounded-md border border-border bg-surface">
      <header className="flex items-center gap-3 py-2 pr-2 pl-4">
        <div className="flex min-w-0 flex-1 flex-col">
          <h3 className="truncate text-base font-semibold">{host.name}</h3>
          <div className="flex flex-wrap items-center gap-x-2">
            <StatusText tone={state.tone}>{state.label}</StatusText>
            {path && <span className="text-xs text-muted">{path}</span>}
          </div>
        </div>
        <Button variant="ghost" size="icon" aria-label={`${host.name} entfernen`} onClick={onRemove}>
          <Icon icon={X} />
        </Button>
      </header>

      {host.state.kind === "needs_password" && (
        <form className="flex flex-col gap-3 border-t border-border px-4 py-3" onSubmit={onSubmit}>
          <Field
            label="Passwort"
            description="Das Passwort bekommst du vom Host."
            error={passwordError ?? passwordReason(host.state.reason)}
            input={(wiring) => <PasswordInput {...wiring} autoComplete="current-password" required />}
          />
          <Button type="submit" disabled={busy} className="self-end">
            <Icon icon={KeyRound} size={16} />
            Verbinden
          </Button>
        </form>
      )}
      {(host.state.kind === "offline" || host.state.kind === "blocked") && (
        <div className="border-t border-border px-4 py-3">
          <Notice tone={host.state.kind === "blocked" ? "danger" : "muted"} icon={TriangleAlert}>
            {host.state.reason}. {host.state.kind === "offline" && "GameTunnel versucht es weiter."}
          </Notice>
        </div>
      )}

      {host.servers.length > 0 && (
        <ul className="flex flex-col border-t border-border" aria-label={`Server von ${host.name}`}>
          {host.servers.map((server) => (
            <ServerRow key={server.id} server={server} copied={copiedKey === `${host.id}/${server.id}`} onCopy={() => onCopy(server)} />
          ))}
        </ul>
      )}
      {host.loopback_fallback && host.state.kind === "online" && (
        <div className="border-t border-border px-4 py-3">
          <Notice icon={Info}>Dieses System kennt nur 127.0.0.1. Zwei Hosts mit demselben Spiel gehen hier nicht gleichzeitig.</Notice>
        </div>
      )}
    </article>
  );
}

function ServerRow({ server, copied, onCopy }: { server: ServerView; copied: boolean; onCopy: () => void }) {
  const state = serverStatus(server.status);
  return (
    <li className="flex flex-col gap-1 px-4 py-2.5">
      <div className="flex items-center gap-3">
        <div className="flex min-w-0 flex-1 flex-col">
          <div className="flex items-center gap-2">
            <span className="truncate text-base font-medium">{server.name}</span>
            <StatusText tone={state.tone}>{state.label}</StatusText>
          </div>
          <Code className="text-muted">{server.address}</Code>
        </div>
        <Button onClick={onCopy} disabled={server.conflicts.length > 0} aria-label={`Adresse von ${server.name} kopieren`}>
          <Swap swapKey={copied ? "kopiert" : "kopieren"}>
            <Icon icon={copied ? Check : Copy} size={16} />
            {copied ? "Kopiert" : "Kopieren"}
          </Swap>
        </Button>
      </div>
      <p className="text-xs text-muted">{server.hint}</p>
      {server.conflicts.map((conflict) => (
        <p key={conflict} className="text-xs text-warning">
          {conflict}
        </p>
      ))}
    </li>
  );
}
