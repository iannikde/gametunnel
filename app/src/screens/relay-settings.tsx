import { useEffect, useState } from "react";
import { useRelayStore } from "../store/relay-store";
import { Button } from "../ui/button";
import { Field } from "../ui/field";
import { Input } from "../ui/input";

export function RelaySettings() {
  const [open, setOpen] = useState(false);
  const { relay, draft, busy, error, refresh, edit, connect, disconnect } = useRelayStore();
  const address = draft ?? relay?.url ?? "";

  useEffect(() => {
    if (!open) return;
    void refresh();
    const timer = setInterval(() => void refresh(), 5000);
    return () => clearInterval(timer);
  }, [open, refresh]);

  return (
    <details className="border-t border-border pt-2" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="cursor-pointer py-3 font-medium">Eigenes Relay verbinden</summary>
      <form
        className="flex flex-col gap-3 pb-2"
        onSubmit={(event) => {
          event.preventDefault();
          void connect();
        }}
      >
        <p className="text-muted">
          Bei einer direkten Verbindung braucht ihr kein Relay. Stockt das Bild über ein kostenloses Relay, könnt ihr hier ein eigenes
          verbinden.
        </p>
        <Field
          label="Adresse des iroh-Relays"
          error={error}
          description="Das Relay muss schon eingerichtet sein. Beim Anbieter können Kosten entstehen. Keine Zugangsdaten eingeben."
          input={(wiring) => (
            <Input
              {...wiring}
              placeholder="relay.beispiel.de"
              inputMode="url"
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
              maxLength={268}
              disabled={busy}
              value={address}
              onChange={(event) => edit(event.target.value)}
            />
          )}
        />
        <p role="status" className="break-all text-xs text-muted">
          {busy
            ? "Verbindung wird geprüft …"
            : !relay
              ? "Status wird geladen …"
              : !relay.url
                ? "Kein eigenes Relay ausgewählt"
                : relay.connected
                  ? `Verbunden mit ${relay.url}`
                  : `Eigene Verbindung inaktiv · ${relay.url}`}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          {relay?.url && (
            <Button disabled={busy} onClick={() => void disconnect()}>
              {relay.connected ? "Trennen" : "Entfernen"}
            </Button>
          )}
          <Button type="submit" disabled={busy || !address.trim() || !!(relay?.connected && relay.url === address.trim())}>
            Verbinden
          </Button>
        </div>
      </form>
    </details>
  );
}
