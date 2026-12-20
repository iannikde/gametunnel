import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it } from "vitest";

import { usePasswordStore } from "../store/password-store";
import { PasswordInput } from "./password-input";

describe("Passworteingabe", () => {
  beforeEach(() => {
    usePasswordStore.setState(usePasswordStore.getInitialState());
  });

  it("beginnt verdeckt und hat eine beschriftete Schaltfläche ohne Formularversand", () => {
    const markup = renderToStaticMarkup(createElement(PasswordInput, { id: "host", autoComplete: "new-password", required: true }));
    expect(markup).toContain('type="password"');
    expect(markup).toContain('type="button"');
    expect(markup).toContain('aria-label="Passwort anzeigen"');
    expect(markup).toContain('aria-controls="host"');
    expect(markup).toContain('aria-pressed="false"');
  });

  it("zeigt höchstens ein Passwort und berücksichtigt späte Aufräumaktionen anderer Felder", () => {
    const { toggle, hide } = usePasswordStore.getState();
    toggle("a");
    expect(usePasswordStore.getState().visibleId).toBe("a");
    toggle("b");
    hide("a");
    expect(usePasswordStore.getState().visibleId).toBe("b");
    toggle("b");
    expect(usePasswordStore.getState().visibleId).toBeNull();
    toggle("a");
    hide("a");
    expect(usePasswordStore.getState().visibleId).toBeNull();
  });
});
