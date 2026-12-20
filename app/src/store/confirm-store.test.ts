import { describe, expect, it } from "vitest";

import { useConfirmStore } from "./confirm-store";

const question = { title: "Entfernen?", description: "…", confirmLabel: "Entfernen" };

describe("confirm-store", () => {
  it("liefert die Antwort und schließt die Frage", async () => {
    const answer = useConfirmStore.getState().ask(question);
    expect(useConfirmStore.getState().pending).toEqual(question);
    useConfirmStore.getState().answer(true);
    expect(await answer).toBe(true);
    expect(useConfirmStore.getState().pending).toBeNull();
  });

  it("beantwortet eine überholte Frage mit nein", async () => {
    const first = useConfirmStore.getState().ask(question);
    const second = useConfirmStore.getState().ask({ ...question, title: "Andere Frage?" });
    expect(await first).toBe(false);
    useConfirmStore.getState().answer(true);
    expect(await second).toBe(true);
  });
});
