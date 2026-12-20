# Änderungen

## Unveröffentlicht

**Gemeinsam spielen mit 0.1.0** funktioniert in beiden Richtungen. Sowohl der Host als auch die mitspielende Person können zuerst aktualisieren. Für die Sicherheitskorrekturen empfehlen wir allen das Update.

### Updates in der Windows-App

- GameTunnel sucht beim Start und alle sechs Stunden im Hintergrund nach Updates. In den Einstellungen kannst du jederzeit selbst suchen.
- „Jetzt aktualisieren“ lädt den passenden Installer und prüft Signatur und Version. Bei aktivem Hosten, einer laufenden Verbindung oder einer neuen Hauptversion fragt die App vor dem Neustart nach. Mit „Später“ spielst du weiter.
- Wer noch 0.1.0 nutzt, muss die erste Version mit dieser Funktion einmal von Hand installieren.

### Einfacher einladen und mitspielen

- „Hosten“ führt von der Spielauswahl über das Passwort zum Start und zur Einladung. Wer schon hostet, bestätigt jede weitere Serverfreigabe.
- „Mitspielen“ öffnet bekannte Einladungen direkt. Die App zeigt den Menüweg im Spiel und kopiert die passenden Werte. Satisfactory bekommt Adresse und Port getrennt, Minecraft Java bekommt beides mit einem Klick. Technische Angaben stehen unter „Verbindungsdetails“.
- „Ja, merken“ zeigt beim nächsten Start direkt den Weg zum gespeicherten Server im Spiel. „Erneut einrichten“ bringt die Kopierknöpfe zurück. Ändert sich die Adresse oder der Spielport, erscheint die Einrichtung automatisch.
- Bei einer erkannten Windows-Standardinstallation lässt sich Factorio auf Wunsch direkt starten. Für Valheim mit Crossplay erklärt die App den Beitritt über den Spielcode.

### Sicherheit und Zuverlässigkeit

- Das Entfernen eines Freundes oder Servers beendet auch laufende Weiterleitungen. Beim Wechsel der Zieladresse werden bestehende Sitzungen getrennt. Ein Passwortwechsel macht laufende Anmeldungen mit dem alten Passwort ungültig.
- Ohne nutzbare LAN-Adresse pausiert das Hosten. Alte Loopback-Ziele bleiben gesperrt und können in den Einstellungen korrigiert werden.
- Gleichzeitig laufende Anmeldungen, UDP-Zuordnungen und lokale Listener sind begrenzt. Je Host gelten maximal 20 Server und 128 Ports einschließlich Protokoll.
- Bei fehlerhaften Einstellungen bleibt kein unsichtbarer Host aktiv. Unter Unix schützt GameTunnel neu geschriebene Einstellungen und bestehende Passwortdateien mit privaten Dateirechten.
- Die App verdeckt Passwörter standardmäßig. Die Kommandozeile fragt mit `--password` verdeckt nach dem Passwort. Skripte verwenden jetzt `--password-stdin` über eine Pipe. Alte Aufrufe mit Passwort als Argument müssen angepasst werden.
- Der Standardname ist „Spieler“. Die Kommandozeile filtert Steuerzeichen aus Texten der Gegenstelle.
- Satisfactory-Server schreiben keine Warnungen mehr ins Log („Failed to initialize SSL state for socket HTTP request“, „Error accepting expected connection“). GameTunnel prüft den Status jetzt über die offizielle Statusabfrage auf UDP 7777 statt über einen kurzen Verbindungsaufbau zu TCP 7777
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
