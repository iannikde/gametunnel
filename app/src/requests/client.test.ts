import { beforeEach, describe, expect, it } from "vitest";

import { configureRequests, request, subscribe } from "./client";

describe("request", () => {
  beforeEach(() => {
    configureRequests({ invoke: async () => null, listen: async () => () => {} });
  });

  it("liefert Daten und keinen Fehler", async () => {
    configureRequests({ invoke: async (cmd, args) => ({ cmd, args }), listen: async () => () => {} });
    const [data, error] = await request<{ cmd: string }>("profiles", { a: 1 });
    expect(error).toBeNull();
    expect(data).toEqual({ cmd: "profiles", args: { a: 1 } });
  });

  it("reicht Fehler des Backends unverändert weiter", async () => {
    const backend = { kind: "invalid", message: "Passwort ist leer" };
    configureRequests({ invoke: () => Promise.reject(backend), listen: async () => () => {} });
    const [data, error] = await request("host_set_password");
    expect(data).toBeNull();
    expect(error).toEqual(backend);
  });

  it("macht aus anderen Fehlern einen ipc-Fehler mit Lösung", async () => {
    configureRequests({ invoke: () => Promise.reject("command not found"), listen: async () => () => {} });
    const [, error] = await request("gibt_es_nicht");
    expect(error?.kind).toBe("ipc");
    expect(error?.message).toContain("neu starten");
  });

  it("wirft auch bei unbekannten Fehlerformen nicht", async () => {
    configureRequests({ invoke: () => Promise.reject({ kind: "seltsam" }), listen: async () => () => {} });
    const [, error] = await request("x");
    expect(error?.kind).toBe("ipc");
  });
});

describe("subscribe", () => {
  it("reicht die Nutzlast an den Handler", async () => {
    let send: (payload: unknown) => void = () => {};
    configureRequests({
      invoke: async () => null,
      listen: async (_event, handler) => {
        send = handler;
        return () => {};
      },
    });
    const received: unknown[] = [];
    await subscribe<number>("host-status", (n) => received.push(n));
    send(42);
    expect(received).toEqual([42]);
  });

  it("liefert eine Abbestell-Funktion, auch wenn das Abonnieren scheitert", async () => {
    configureRequests({ invoke: async () => null, listen: () => Promise.reject(new Error("weg")) });
    const unsubscribe = await subscribe("x", () => {});
    expect(typeof unsubscribe).toBe("function");
  });
});
