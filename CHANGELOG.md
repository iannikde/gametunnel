# Änderungen

## Unveröffentlicht

## 0.3.1-experimental.7 – Vorabversion

Für flüssigere Couch-Koop-Bilder aktualisiere den Host. Stabil bleibt 0.3.0.

- Couch-Koop läuft gleichmäßiger. Die Aufnahme folgt dem Takt des Spiels, auch bei Bildschirmen über 60 Hz.
- Der Stream braucht weniger Bandbreite.
- Bei Gästen gehen durch kleine Schwankungen im Netz weniger Bilder verloren. Bei hohem Ping sind mehr Bilder pro Sekunde möglich.
- F8 zeigt zusätzlich, wie viele Bilder das Spiel liefert, wie lange der Host dafür braucht und die längste Lücke.

## 0.3.1-experimental.6 – Vorabversion

Für die gemeinsame Freundesliste aktualisiert beide PCs. Mit älteren Versionen läuft alles wie bisher weiter. Stabil bleibt 0.3.0.

- Nach einer angenommenen Einladung seht ihr euch gegenseitig unter **Freunde**, in beiden Reitern.
- „Online“ heißt jetzt: GameTunnel ist bei der anderen Person offen. Hosten muss dafür niemand. Auch der Chat geht ohne laufendes Hosten.
- Zugriff auf Spiele gibt es weiterhin erst, wenn jemand hostet. Ist ein Freund da, startest du das Hosten direkt in seinem Menü und lädst ihn danach ein.
- „Freund entfernen“ löscht die Person ganz, egal wer wen eingeladen hat.

## 0.3.1-experimental.5 – Vorabversion

Für Couch-Koop aktualisiere den Host. Stabil bleibt 0.3.0.

- Wähle bis zu 60 FPS oder ein Qualitätsprofil. „Automatisch“ passt Bildgröße und Bildrate je Gast an. GameTunnel merkt sich deine Wahl.
- Pausiere Bild, Ton und Steuerung ohne neue Einladung.
- Gäste sehen mit F8 Bildrate, Auflösung, Datenrate und Ping.
- Aktiviere „Mich selbst einladen“ und teste über das Relay. Nach 30 Sekunden kannst du die Empfehlung übernehmen.

## 0.3.1-experimental.4 – Vorabversion

Für diese Korrektur aktualisiere den PC, auf dem das Spiel läuft. Die stabile Version bleibt 0.3.0.

- Beim Couch-Koop bleibt dein Spielfenster unverändert. GameTunnel legt keine vergrößerte Ansicht mehr darüber und holt minimierte Spiele nicht selbst in den Vordergrund.
- Die Vorschau zeigt das ganze Spielfenster. Öffne ein minimiertes Spiel dafür selbst. Für jeden Gast kannst du einen Ausschnitt markieren oder das ganze Bild freigeben.

## 0.3.1-experimental.3 – Vorabversion

Für alle neuen Funktionen aktualisiert beide PCs. Die stabile Version bleibt 0.3.0.

- Lade Gäste für jede Couch-Koop-Runde über „Meine Spiele → Einladen“ neu ein.
- Zeige beim Split-Screen jedem Gast das ganze Spielfenster oder seinen Ausschnitt.
- Ändere die Auflösung auch im Spiel. Standard ist 1080p.
- Neu sind Spielton, Vollbild ohne Leiste und Eingaben mit beiden Analogsticks.
- In den Einstellungen kannst du die Version deiner Freunde anzeigen und ein eigenes iroh-Relay verbinden.

## 0.3.1-experimental.2 – Vorabversion

Diese Änderungen gibt es über **Einstellungen → Experimentelle Updates erhalten**. Für den regulären Update-Kanal bleibt 0.3.0 aktuell.

- Der Direktchat speichert neue Nachrichten automatisch verschlüsselt und öffnet sich ohne Chat-Passwort. Der Schlüssel ist an dein Benutzerkonto gebunden. Alte Textdateien bleiben unverändert. Aktualisiert beide PCs, damit beide lokalen Kopien geschützt sind.
- Der Host kann den Controller-Treiber freiwillig im EXE-Setup oder in GameTunnel einrichten. Updates installieren keinen Treiber.
- Die Fensterauswahl für Couch-Koop enthält auch minimierte Spiele. GameTunnel versucht, sie vor der Vorschau oder dem Start wiederherzustellen.

## 0.3.1-experimental.1 – Vorabversion

Diese Testversion kann Fehler enthalten. 0.3.0 bleibt die aktuelle stabile Version. Für weitere Vorabversionen schalte in den Einstellungen **Experimentelle Updates erhalten** ein. Beim Ausschalten behältst du die installierte Version, bis eine neuere stabile Version erscheint.

- Die Update-Suche berücksichtigt auf Wunsch auch signierte Vorabversionen. Vor der Installation fragt GameTunnel nach.
- Über die Sprechblase schreibt ihr euch direkt und verschlüsselt. Der Verlauf liegt als Textdatei auf jedem PC und kann dort einzeln oder vollständig gelöscht werden.
- Mit **Alle Chats schützen** verschlüsselst du auch bereits gespeicherte Nachrichten auf diesem PC mit einem eigenen Passwort. Nach dem Neustart bleiben die Chats gesperrt, bis du sie wieder entsperrst.
- **Couch-Koop** bietet ein lokales Doppel-Pong zum Ausprobieren. Unter Windows 11 x64 lässt sich außerdem ein einzelnes Spielfenster mit einem Gast teilen. Diese experimentelle Variante braucht beim Host einen virtuellen Controller und überträgt bisher nur das Bild.
- Mit **Bild aufteilen** kannst du bei einem festen Split-Screen zwei bis vier Bereiche in einer lokalen Vorschau festlegen. Du behältst Platz 1 und kannst deine Ansicht vergrößern. Jeder zugewiesene Freund erhält per HTTPS-Einladung seinen eigenen Bildausschnitt und steuert einen eigenen virtuellen Controller.
- Das Eingabefeld für Browser-Spiele zeigt Adresse und Port ohne `http://` als Beispiel. Die volle HTTP-Adresse bleibt gültig.
- Mit dem Beispielspiel [Sternenjagd](https://github.com/iannikde/gametunnel/tree/v0.3.1-experimental.1/scripts/sternenjagd) könnt ihr Browser-Einladungen und den gemeinsamen Spielstand zu zweit ausprobieren. Nur der Host startet den Spielserver.

Für den gemeinsamen Test von Chat und Couch-Koop installiert ihr am besten beide diese Vorabversion. Normale Spielserver bleiben mit 0.1.0, 0.2.0 und 0.3.0 kompatibel.

## 0.3.0 – 2026-12-22

Spiele jetzt Browser-Spiele mit Freunden. Starte dein Spiel lokal und wähle unter „Hosten“ die Option „Browser-Spiel hinzufügen“. Über die drei Punkte neben einem verbundenen Freund kannst du ihn einladen.

Für Browser-Spiele brauchen beide Seiten 0.3.0. Normale Spielserver funktionieren weiterhin mit 0.1.0 und 0.2.0, egal wer hostet.

### Browser-Spiele unter Windows (experimentell)

- Lokale Browser-Spiele lassen sich per HTTP hinzufügen und einzeln für verbundene Freunde freigeben. Ein Rechtsklick oder **…** öffnet die Auswahl. Die Einladung erscheint mit einem kurzen Systemton und öffnet das Spiel auf Wunsch im Browser.
- Die Windows-App kann dafür lokales HTTPS einschließlich WebSockets einrichten. Das Zertifikat lässt sich in den Einstellungen wieder entfernen. Der Host kann sein Spiel auch allein per HTTPS ausprobieren.
- Bestätige die Einrichtung des lokalen Zertifikats nur, wenn du sie selbst gestartet hast. Brich bei einer Zertifikatswarnung im Browser ab. Lade nur vertraute Personen ein, da sie auf den gesamten ausgewählten Webserver zugreifen können, bei Entwicklungsservern auch auf Quellcode.

### Weitere Änderungen

- Die Desktop-App hat eine feste Fenstergröße von 420 × 600. Listen und Dialoge lassen sich ohne sichtbare Scrollbalken weiter durchblättern.
- Für Mitwirkende gibt es einen separaten [Controller-Test unter Windows](https://github.com/iannikde/gametunnel#optionaler-controller-test-für-windows-11-x64). Er prüft lokal mit C-Dogs SDL, ob sich zwei Figuren unabhängig steuern lassen. Die normale App bleibt treiberfrei.

## 0.2.0 – 2026-12-20

**Du kannst mit Freunden auf 0.1.0 weiterspielen.** Es ist egal, wer zuerst aktualisiert oder den Server hostet. Wegen der Sicherheitskorrekturen empfehlen wir allen das Update.

**Umstieg von 0.1.0** – Lade den Windows-Installer für 0.2.0 einmal von Hand herunter. Künftige Updates kannst du direkt in der installierten App einspielen.

### Updates in der Windows-App

- GameTunnel sucht beim Start und alle sechs Stunden im Hintergrund nach Updates. Unter „Einstellungen“ kannst du die Suche jederzeit selbst starten.
- „Jetzt aktualisieren“ lädt den passenden Installer und prüft Signatur und Version. Bei aktivem Hosten, einer laufenden Verbindung oder einer neuen Hauptversion fragt die App vor dem Neustart nach. Mit „Später“ spielst du weiter.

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
- GameTunnel fragt Satisfactory über die offizielle UDP-Statusabfrage ab. Der bisherige TCP-Verbindungsversuch konnte Warnungen im Serverprotokoll auslösen.
- Die Verbindungsdetails zeigen auch dann den richtigen Weg an, wenn GameTunnel schon beim Verbindungsaufbau vom Relay auf eine direkte Verbindung wechselt.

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
