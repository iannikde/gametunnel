import { beforeEach, describe, expect, it, vi } from "vitest";

import * as host from "../requests/host";
import { useHostStore } from "./host-store";

vi.mock("../requests/host", () => ({
  addServer: vi.fn(),
  copyInvite: vi.fn(),
  detectServers: vi.fn(async () => [[], null]),
  getHostStatus: vi.fn(),
  removeFriend: vi.fn(),
  removeServer: vi.fn(),
  setHostingEnabled: vi.fn(),
  setHostPassword: vi.fn(),
}));

const invalid = (message: string): [null, { kind: "invalid"; message: string }] => [null, { kind: "invalid", message }];

describe("host-store", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    useHostStore.setState({ dialog: null, formError: null, error: null, busy: false, detected: [] });
  });

  it("schließt den Passwort-Dialog nach dem Speichern", async () => {
    vi.mocked(host.setHostPassword).mockResolvedValue([null, null]);
    useHostStore.getState().openDialog("password");
    expect(await useHostStore.getState().savePassword("Gras-Tisch 42")).toBe(true);
    expect(useHostStore.getState().dialog).toBeNull();
    expect(host.setHostPassword).toHaveBeenCalledWith("Gras-Tisch 42");
  });

  it("lässt den Dialog bei Fehlern offen und zeigt den Text", async () => {
    vi.mocked(host.setHostPassword).mockResolvedValue(invalid("Passwort ist leer"));
    useHostStore.getState().openDialog("password");
    expect(await useHostStore.getState().savePassword("")).toBe(false);
    expect(useHostStore.getState().dialog).toBe("password");
    expect(useHostStore.getState().formError).toBe("Passwort ist leer");
  });

  it("prüft nach dem Hinzufügen erneut auf laufende Server", async () => {
    vi.mocked(host.addServer).mockResolvedValue([null, null]);
    vi.mocked(host.detectServers).mockResolvedValue([[], null]);
    useHostStore.getState().openDialog("add-server");
    vi.mocked(host.detectServers).mockClear();
    expect(await useHostStore.getState().addServer({ profileId: "minecraft" })).toBe(true);
    expect(host.detectServers).toHaveBeenCalledTimes(1);
    expect(useHostStore.getState().dialog).toBeNull();
  });

  it("legt Fehler außerhalb von Dialogen in error", async () => {
    vi.mocked(host.removeServer).mockResolvedValue([null, { kind: "not_found", message: "Server nicht gefunden" }]);
    expect(await useHostStore.getState().removeServer("s9")).toBe(false);
    expect(useHostStore.getState().error).toBe("Server nicht gefunden");
  });

  it("merkt sich erkannte Server", async () => {
    vi.mocked(host.detectServers).mockResolvedValue([["satisfactory"], null]);
    await useHostStore.getState().detect();
    expect(useHostStore.getState().detected).toEqual(["satisfactory"]);
  });
});
