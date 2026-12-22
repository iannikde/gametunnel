import { beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "../requests/relay";
import { useRelayStore } from "./relay-store";

vi.mock("../requests/relay", () => ({ relayStatus: vi.fn(), relayConnect: vi.fn(), relayDisconnect: vi.fn() }));
const relay = useRelayStore.getState;
const standard = { url: null, connected: false };
const own = { url: "https://relay.example.org/", connected: true };

describe("Eigenes Relay", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    useRelayStore.setState(useRelayStore.getInitialState(), true);
  });

  it("verbindet einmal und ignoriert eine veraltete Statusantwort", async () => {
    vi.mocked(api.relayStatus).mockResolvedValue([standard, null]);
    vi.mocked(api.relayConnect).mockResolvedValue([own, null]);
    const old = relay().refresh();
    relay().edit(" relay.example.org ");
    const connecting = relay().connect();
    expect(await relay().connect()).toBe(false);
    expect(await connecting).toBe(true);
    expect(await old).toBe(false);
    expect(api.relayConnect).toHaveBeenCalledExactlyOnceWith("relay.example.org");
    expect(relay().relay).toEqual(own);
    vi.mocked(api.relayDisconnect).mockResolvedValue([standard, null]);
    expect(await relay().disconnect()).toBe(true);
    expect(relay().relay).toEqual(standard);
    expect(relay().draft).toBeNull();
  });

  it("bewahrt die letzte Auswahl nach einem Fehler und überschreibt die Eingabe beim Statuswechsel nicht", async () => {
    useRelayStore.setState({ relay: own });
    relay().edit("anderes.example.org");
    vi.mocked(api.relayConnect).mockResolvedValue([null, { kind: "failed", message: "Kein Relay" }]);
    expect(await relay().connect()).toBe(false);
    expect(relay().relay).toEqual(own);
    vi.mocked(api.relayStatus).mockResolvedValue([{ ...own, connected: false }, null]);
    await relay().refresh();
    expect(relay().relay?.connected).toBe(false);
    expect(relay().error).toBe("Kein Relay");
    expect(relay().draft).toBe("anderes.example.org");
  });

  it("sendet keine Zugangsdaten an das Backend", async () => {
    for (const url of ["https://user:pass@relay.example.org", "https://relay.example.org/?token=test"]) {
      relay().edit(url);
      expect(await relay().connect()).toBe(false);
      expect(relay().draft).toBe("");
    }
    expect(api.relayConnect).not.toHaveBeenCalled();
  });
});
