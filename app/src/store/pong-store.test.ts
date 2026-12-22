import { beforeEach, expect, it, vi } from "vitest";
import * as api from "../requests/pong";
import { usePongStore } from "./pong-store";

vi.mock("../requests/pong", () => ({ pongEnabled: vi.fn(), setPongEnabled: vi.fn() }));
const state = usePongStore.getState;

beforeEach(() => {
  vi.resetAllMocks();
  usePongStore.setState(usePongStore.getInitialState(), true);
});

it("blendet Pong erst nach erfolgreichem Lesen der gespeicherten Auswahl ein", async () => {
  expect(state().enabled).toBe(false);
  vi.mocked(api.pongEnabled).mockResolvedValue([true, null]);
  await state().load();
  expect(state().enabled).toBe(true);
  vi.mocked(api.setPongEnabled).mockResolvedValue([null, null]);
  await state().change(false);
  expect(state().enabled).toBe(false);
  expect(api.setPongEnabled).toHaveBeenCalledWith(false);
});

it("behält die letzte Auswahl bei einem Schreibfehler und ignoriert Doppelklicks", async () => {
  vi.mocked(api.setPongEnabled).mockResolvedValue([null, { kind: "failed", message: "Speichern fehlgeschlagen" }]);
  const first = state().change(true);
  expect(await state().change(true)).toBe(false);
  expect(await first).toBe(false);
  expect(api.setPongEnabled).toHaveBeenCalledOnce();
  expect(state().enabled).toBe(false);
  expect(state().error).toBe("Speichern fehlgeschlagen");
});
