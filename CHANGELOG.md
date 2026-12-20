# Änderungen

## Unveröffentlicht

- Die Anzeige des Wegs (direkt oder Relay) verpasst keinen Wechsel mehr, der genau beim Verbinden passiert

## 0.1.0 – 2026-12-20

Erste Fassung.

- Windows-Installer als EXE (ohne Admin-Rechte) und als MSI
- Desktop-App für Windows mit den Reitern „Hosten“ und „Mitspielen“, Symbol im Infobereich, hell und dunkel
- Spielserver ohne Portfreigabe teilen: Satisfactory, Minecraft Java, Valheim, Factorio, Terraria, Project Zomboid oder eigene TCP- und UDP-Ports
- Direkte Verbindung per Hole Punching, sonst über kostenlose Relays; Wechsel zwischen den Wegen ohne Abbruch
- Anmeldung mit Host-ID und Passwort (SPAKE2), danach ohne Passwort; Freunde entfernen, Passwort ändern
- Einladung als Text mit Link `gametunnel://join/<ID>`
- Laufende Spielserver werden erkannt und mit einem Klick übernommen
- Kommandozeile `gametunnel` mit `host`, `join`, `check-loopback` und `relays`
