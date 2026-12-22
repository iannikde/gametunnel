import { beforeEach, expect, it, vi } from "vitest";

import * as display from "../requests/display";
import { useDisplayStore } from "./display-store";
import { usePongStore } from "./pong-store";

vi.mock("../requests/display", () => ({ showPeerVersions: vi.fn(), setShowPeerVersions: vi.fn() }));
const state = useDisplayStore.getState;

beforeEach(() => {
  vi.resetAllMocks();
  useDisplayStore.setState(useDisplayStore.getInitialState(), true);
});

it("zeigt Versionen erst nach dem Laden an und schaltet sie unabhängig von Pong um", async () => {
  expect(state().enabled).toBe(false);
  vi.mocked(display.showPeerVersions).mockResolvedValue([true, null]);
  const loading = state().load();
  expect(await state().change(false)).toBe(false);
  expect(display.setShowPeerVersions).not.toHaveBeenCalled();
  expect(await loading).toBe(true);
  expect(state().enabled).toBe(true);
  expect(usePongStore.getState().enabled).toBe(false);
  vi.mocked(display.setShowPeerVersions).mockResolvedValue([null, null]);
  expect(await state().change(false)).toBe(true);
  expect(display.setShowPeerVersions).toHaveBeenCalledWith(false);
  expect(state().enabled).toBe(false);
});

it("lässt die Versionsanzeige bei einem Lesefehler aus und erlaubt eine neue Auswahl", async () => {
  vi.mocked(display.showPeerVersions).mockResolvedValue([null, { kind: "failed", message: "Lesen fehlgeschlagen" }]);
  expect(await state().load()).toBe(false);
  expect(state()).toMatchObject({ enabled: false, error: "Lesen fehlgeschlagen", busy: false });
  vi.mocked(display.setShowPeerVersions).mockResolvedValue([null, null]);
  expect(await state().change(true)).toBe(true);
  expect(state()).toMatchObject({ enabled: true, error: null });
});
