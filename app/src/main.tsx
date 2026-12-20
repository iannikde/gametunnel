// Einstieg: Plattform einrichten, dann die Oberfläche zeichnen.
import "./tokens/tokens.css";

import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { MotionConfig } from "motion/react";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { configureRequests } from "./requests/client";
import { AppShell } from "./screens/app-shell";

async function setupPlatform() {
  if (isTauri()) {
    configureRequests({
      invoke: (command, args) => invoke(command, args),
      listen: (event, handler) => listen(event, (e) => handler(e.payload)),
    });
  } else if (import.meta.env.DEV) {
    // Vorschau im Browser mit Beispieldaten, nur beim Entwickeln.
    const { fakePlatform } = await import("./dev/fake-backend");
    configureRequests(fakePlatform());
  }
}

const root = document.getElementById("root");
if (root) {
  void setupPlatform().then(() => {
    createRoot(root).render(
      <StrictMode>
        <MotionConfig reducedMotion="user">
          <AppShell />
        </MotionConfig>
      </StrictMode>,
    );
  });
}
