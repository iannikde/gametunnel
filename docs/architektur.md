# Aufbau

So ist GameTunnel gebaut, Stand Version 0.3.

## Schichten

```
Spiel beim Freund ──► 127.0.0.N:<Originalport>
                      │
                      Weiterleitung   TCP: ein QUIC-Stream je Verbindung
                                      UDP: QUIC-Datagramme mit 6-Byte-Kopf
                      │
                      Sitzung         eine iroh-QUIC-Verbindung je Host-Freund-Paar,
                                      Ende-zu-Ende-verschlüsselt, Anmeldung per Schlüssel
                      │
                      ═══ Wege (iroh) ═══   misst und wechselt, die Sitzung bleibt bestehen
                      │          │               │
                    direkt     direkt          Gratis-Relays
                    IPv6       IPv4            (n0 und eigene
                               Hole Punching    aus relays.toml)
                      │
Host-App ──► Spielserver über die LAN-Adresse des Hosts (nicht 127.0.0.1)
```

Das Spiel spricht immer mit derselben lokalen Adresse. Darunter wechselt nur der Weg. Weil die Sitzung über dem Weg liegt, überleben auch TCP-Verbindungen einen Wechsel: Es gehen höchstens ein paar Pakete verloren, die QUIC erneut sendet.

## Pakete

| Paket | Inhalt |
|---|---|
| `crates/gametunnel-core` | Kern ohne Oberfläche. `app.rs` startet alles auf einem Endpoint; `host/` und `friend.rs` sind die beiden Dienste; `forward/` leitet weiter; `control.rs` und `wire.rs` sind das Protokoll; `auth.rs` die Anmeldung; `config.rs`, `relays.rs`, `profile.rs` die Einstellungen; `detect.rs` erkennt laufende Server; `query.rs` ist die Statusabfrage für Satisfactory; `invite.rs` baut und liest Einladungen |
| `crates/gametunnel-cli` | Programm `gametunnel`: `host`, `join`, `check-loopback`, `relays` |
| `crates/gametunnel-controller-test` | Windows-Bibliothek für Fensteraufnahme und virtuellen Controller in der App. Der eigenständige Test nutzt zusätzlich C-Dogs SDL. VIIPER läuft mit eigener lokaler Anmeldung und zwei dynamischen Ports auf 127.0.0.1. XInput muss die Testbewegung und Neutralstellung auf einem neuen Controllerplatz bestätigen. |
| `app/src-tauri` | Desktop-App `gametunnel-app`: Befehle für die Oberfläche (`commands.rs`), Symbol im Infobereich (`tray.rs`), Start und Ende (`lib.rs`) |
| `app/src` | Oberfläche in React + TypeScript, Schichten `tokens/` → `ui/` → `ui/motion/` → `screens/` → `store/` → `requests/` |

## Kern

`GameTunnel` (in `app.rs`) besitzt einen iroh-Endpoint mit der gespeicherten Identität und startet darauf zwei Dienste. Beide geben ihren Zustand als `watch`-Kanal heraus, den CLI und App anzeigen.

- **Host-Dienst** (`HostService`): nimmt Verbindungen an, prüft die Anmeldung, schickt die Server-Liste und leitet freigegebene Ports zum Spielserver weiter. Prüft alle 5 s, ob ein Server läuft: Satisfactory über seine Statusabfrage auf dem UDP-Spielport (Lightweight Query API), alle anderen per TCP-Verbindungsaufbau; reine UDP-Server zeigen „Status unbekannt“. Satisfactory bekommt die eigene Abfrage, weil der Server jeden bloßen Verbindungsaufbau zu TCP 7777 als Warnung ins Log schreibt („Failed to initialize SSL state …“).
- **Freundes-Dienst** (`FriendService`): hält je gespeichertem Host eine Sitzung, meldet sich an, öffnet die Listener und baut nach Abbrüchen neu auf.
- **Sperre:** `instance.lock` im Konfigurationsordner. Läuft schon ein GameTunnel mit diesem Ordner, startet kein zweiter.

## Identität und Anmeldung

1. Jede Installation hat ein Ed25519-Schlüsselpaar (Datei `key`), das ist zugleich die iroh-Endpoint-ID und die Host-ID. iroh stellt sicher, dass am anderen Ende wirklich dieser Schlüssel sitzt.
2. Beim ersten Kontakt läuft SPAKE2 im Steuerkanal. Der Host speichert nicht das Passwort, sondern einen Schlüssel daraus (Argon2id, Salz aus `gametunnel/1` und Host-ID). Beide Seiten bestätigen das Ergebnis per HMAC. Das Passwort geht nie über die Leitung.
3. Bei Erfolg kommt die ID des Freundes in die Allowlist. Ab dann reicht `Hello { auth: known }`.
4. `host/limiter.rs` begrenzt Fehlversuche auf 5 je Freundes-ID und 30 insgesamt in 15 Minuten. Jeder Passwortversuch reserviert vor dem Austausch einen Platz. Abbrüche zählen als Fehler. Parallel laufen höchstens 8 Passwortprüfungen, eine pro ID. Verbindungsaufbau und Anmeldung haben zusammen 32 Plätze.
5. Unmittelbar vor dem Willkommen prüft der Host die aktuelle Freigabe und trägt die Sitzung unter derselben Sperre ein. Ein Passwortwechsel verwirft noch laufende Nachweise und erhält die Allowlist. „Freund entfernen“ löscht den Eintrag und beendet die Sitzung mit QUIC-Schließcode 10. Das funktioniert auch bei blockiertem Steuerkanal. Bei der Wiederverbindung nach erfolgreicher Anmeldung verwendet der Freund nur seine ID.
6. Hostet der Host gerade nicht, kommen nur Freunde aus der Allowlist herein. Sie bekommen eine Sitzung ohne Freigaben: keine Serverliste, keine Weiterleitung, keine Einladungen. Beide sehen sich damit als online und können chatten. Fremde und ältere Versionen weist der Host mit `NotHosting` ab, eine Anmeldung mit Passwort geht nur beim Hosten. Beim Ein- und Ausschalten trennt der Host alle Sitzungen mit QUIC-Schließcode 13, und die Freunde verbinden sich nach 0,2 Sekunden neu. So erbt keine Sitzung Rechte aus dem vorherigen Zustand.
7. Der Standardname ist „Spieler“. Alte automatisch gesetzte Kontonamen werden beim Laden durch diesen Standard ersetzt. Die CLI liest Passwörter verdeckt oder aus einer Pipe.

## Protokoll

**Kompatibilität beim Spielen** gilt für alle Releases derselben Hauptversion, ausdrücklich auch für 0.x. Host und Freund dürfen unterschiedlich aktuell sein. Erweiterungen müssen optional bleiben und mit älteren Gegenstellen funktionieren. Nur wenn das nicht mehr möglich ist, wechselt die Hauptversion, erstmals auf 1.0.0. Die Versionsnummer der App und die des Netzwerkprotokolls sind unabhängig.

ALPN `gametunnel/1`. Auf einer Verbindung:

- **Steuerkanal:** der erste bidirektionale Stream (Art-Byte 0). JSON-Nachrichten mit 4-Byte-Längenpräfix, höchstens 256 KiB.
  - Freund → Host: `Hello` (Protokollversion, Name, Anmeldung), `Confirm`, `Ping`
  - Host → Freund: `Challenge`, `Welcome`, `Denied` (Grund), `Servers` (Liste mit Name, Profil, Ports, Status), `Pong`. Der Freund versteht auch noch `Removed` von früheren Hosts.
  - Im `Hello` und nach erfolgreicher Anmeldung im `Welcome` steht optional `app_version`. Die selbst gemeldete Versionsnummer dient nur der lokalen Anzeige und wird beim Trennen verworfen. Fehlende oder ungültige Angaben lassen den Status unverändert. Die Protokollversion bleibt 1.
  - Über `presence_supported` im `Hello` bietet der Freund an, auch ohne Hosten verbunden zu bleiben. Der Host antwortet dann mit `presence_only` im `Welcome` und einer leeren Serverliste. Fehlen die Felder, gilt das bisherige Verhalten.
- **TCP:** je Verbindung ein bidirektionaler Stream, Art-Byte 1 und Ziel-Port (u16).
- **Browser-Spiele** werden optional im `Hello` über `web_supported` angeboten. Nur dann darf der Host die Liste `WebInvites` für genau diese Verbindung senden. Eine HTTP-Anfrage nutzt einen bidirektionalen Stream mit Art-Byte 3 und der zufälligen Einladungskennung (128 Bit in 32 Hex-Zeichen). Bei einem WebSocket-Upgrade bleibt der Stream offen. Ältere Versionen bekommen keine neuen Nachrichtentypen.
- **UDP:** QUIC-Datagramme mit 6-Byte-Kopf aus Ziel-Port (u16) und Spieler-Kennung (u32). Pakete über der Datagramm-Grenze gehen über einen unidirektionalen Stream (Art-Byte 2) mit demselben Kopf.

## Weiterleitung

- **Freund:** je Host eine eigene Loopback-Adresse `127.0.0.N` (N ab 2) mit Listenern auf den **Originalportnummern**, weil Satisfactory das verlangt. Ist ein Port belegt, meldet die App den Konflikt am Server. macOS kennt ohne `sudo ifconfig lo0 alias` nur 127.0.0.1; dann fällt der Freund dorthin zurück und sagt das an.
- Der Host erreicht normale TCP- und UDP-Spielserver über die automatisch ermittelte LAN-Adresse oder eine eingestellte Zieladresse. Loopback-Ziele sind dafür gesperrt, weil Spiele lokalen Verbindungen Sonderrechte geben können (Satisfactory mit `AllowInsecureLocalAccess`). Bei fehlender Adresse pausiert das Hosten. Ein Wechsel des Ziels beendet bestehende Sitzungen.
- Jede Portfreigabe hat ein eigenes Abbruchsignal für TCP, UDP und große UDP-Pakete in Streams. Ein erneutes Freigeben belebt alte Verbindungen nicht wieder.
- Eine UDP-Zuordnung bleibt bis zu 120 Sekunden ohne Verkehr bestehen. Je Verbindung sind es höchstens 64, auf dem Host insgesamt 256. Für große UDP-Pakete gilt eine Frist von 10 Sekunden.
- Beide Seiten prüfen die Grenze von 20 Servern und 128 Port-Protokoll-Paaren je Host. Für alle Hosts zusammen öffnet der Freund bis zu 512 lokale Listener. Bei einem Konflikt bleibt die Kopierfunktion für den betroffenen Server gesperrt.

### Direktchat

Die Desktop-App handelt den Chat über das optionale Feld `chat_supported` in beiden Richtungen aus. Erst wenn beide Seiten zustimmen, öffnet der Host einen bidirektionalen Steuerstream. Ein Ausfall des Chats lässt die Spielverbindung weiterlaufen.

Für den Text entsteht bei Bedarf eine zweite iroh-Verbindung ohne Relay, Adresssuche oder Portfreigabe. Die angemeldeten Teilnehmer tauschen temporäre Endpoint-IDs und UDP-Ports aus. Die Ziel-IP stammt vom direkten Pfad der Hauptverbindung. Der separate Kanal schützt vor einem Wechsel von Chatdaten auf ein Relay, wenn der Spieltunnel seinen Weg ändert. Bei restriktivem NAT kann der Aufbau scheitern. Die App weicht dann nicht auf ein Relay aus. Nach zwei Minuten ohne Nachricht schließt sie die Zusatzverbindung.

Der Empfänger quittiert eine Nachricht erst nach dem Speichern. Es gibt keine zentrale Historie und keinen Austausch alter Nachrichten. Die Quittung 1 bestätigt die Speicherung, 0 meldet einen Fehler. Die App versteht weiterhin die Quittung 2 für eine Sperre in der ersten Vorabversion. Ereignisse an die Oberfläche enthalten nur die Kontakt-ID und die Information, ob eine Nachricht eingegangen ist.

Beim ersten Schreiben erzeugt der Rust-Kern pro Konfigurationsordner einen zufälligen 32-Byte-Schlüssel. Unter Windows enthält `chats/device.key` den mit [DPAPI](https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata) für den aktuellen Benutzer geschützten Schlüssel. Unter macOS enthält die Datei eine zufällige Referenz auf einen lokalen, nicht synchronisierten [Schlüsselbundeintrag](https://developer.apple.com/documentation/security/keychain-services). Der Schlüssel bleibt im Backend. Dieser Schutz setzt ein vertrauenswürdiges angemeldetes Konto voraus.

Pro Endpoint-ID speichert GameTunnel bis zu 200 Nachrichten zu je 1.000 Zeichen in `chats/<ID>.gtchat`. [XChaCha20-Poly1305](https://docs.rs/chacha20poly1305/0.10.1/chacha20poly1305/) verschlüsselt alle JSON-Zeilen gemeinsam mit einer frischen zufälligen 24-Byte-Nonce und der Kontakt-ID als authentifizierten Zusatzdaten. Erst die verschlüsselten Daten werden mit der Kennung `GTCHAT2:` in Base64 in eine temporäre Datei geschrieben und atomar übernommen. Dateiname, Größe und Änderungszeit bleiben sichtbar. Ein leerer Verlauf entfernt die Datei.

Fehlt bei bestehenden Verläufen der Schlüssel oder schlägt die Entschlüsselung fehl, bricht die App den betroffenen Vorgang ab. Es gibt keinen Klartextmodus und keine Migration früherer `.txt`-Verläufe. Die verschlüsselte Übertragung funktioniert unabhängig vom lokalen Speicherformat der Gegenstelle.

### Browser-Spiele

- Die Desktop-App prüft auf Wunsch typische lokale HTTP-Ports oder die eingegebene Adresse auf eine HTML-Startseite. Als Ziel kommen ausschließlich `127.0.0.1` und `::1` mit einem festen Port infrage. Die Auswahl gibt noch niemandem Zugriff. Der Host kann sein Spiel auch ohne laufendes Hosten im Browser öffnen.
- Bis zu 20 Browser-Spiele bleiben im Arbeitsspeicher. Eine Einladung ist an das Spiel und genau eine angemeldete Verbindung gebunden. Der Gast bekommt Name und Kennung und kann kein Ziel vorgeben. Erneutes Einladen ersetzt nur die bisherige Einladung dieses Freundes zu diesem Spiel. Das Entfernen des Spiels oder des Freundes und das Ende der Verbindung widerrufen betroffene Zugänge einschließlich offener WebSockets. Je Freund sind 32 Web-Streams gleichzeitig möglich, je Host 128.
- `browser_proxy` verbindet HTTP/1.1 über den authentisierten iroh-Kanal mit dem Spiel. Beide Seiten prüfen Host, Zielpfad und Herkunft. Die Browserseite prüft zusätzlich den konkreten TLS-Namen und Port. Für WebSockets und schreibende Anfragen muss der Origin genau passen. Ein Upgrade ist nur für WebSockets möglich. Normale TCP- und UDP-Freigaben sind unabhängig davon.
- Zum Öffnen erzeugt die App auf dem jeweiligen PC eine eigene zufällige Adresse unter `*.gt-<Zufall>.localhost` und bindet nur an Loopback. Der Browser erhält ausschließlich die lokal erzeugte HTTPS-URL. Es gibt keine Änderung an DNS oder Hosts-Datei.
- `web_identity` erstellt unter Windows nach Zustimmung ein selbstsigniertes TLS-Serverzertifikat für diesen Namensraum mit 180 Tagen Laufzeit. Es ist als Endzertifikat mit Serverauthentifizierung ausgestellt. Der öffentliche Teil kommt in den ROOT-Speicher des aktuellen Benutzers, der private Schlüssel bleibt mit DPAPI geschützt. Vor dem Öffnen werden Name, Schlüsselzuordnung, Gültigkeit und Windows-Vertrauen geprüft. Erneuerung erfordert eine neue Bestätigung. Entfernen beendet die lokalen HTTPS-Sitzungen und löscht den exakten Zertifikatseintrag und die Schlüsseldatei.

### Couch-Koop

Das interaktive NSIS-Setup kann vor der Abschlussseite die freiwillige Treibereinrichtung anbieten. Die beiden genau abgegrenzten Aufrufe der App prüfen den Status bzw. starten nach Auswahl dieselbe Routine wie die Schaltfläche in GameTunnel. Sie starten keine Spiel- oder Netzwerkdienste. Bei passiven Installationen, automatischen Updates und im MSI entfällt die Seite. Das geprüfte USBip-Setup fordert erhöhte Rechte separat an. Eine bereits registrierte Installation wird nicht ersetzt.

Die Fensterauswahl enthält minimierte Spiele mit gesonderter Kennzeichnung. GameTunnel prüft Sichtbarkeit und Fokus, ohne Fenster zu aktivieren oder wiederherzustellen. Das Standbild erfordert ein sichtbares Fenster. Der Stream wartet auf den manuellen Wechsel ins Spiel. Bei Fokusverlust pausieren Aufnahme und Eingaben. Nach der Rückkehr prüft der Adapter das neue Bild und die Neutralstellung.

Nur Browser-Spiele und Doppel-Pong lassen sich auch lokal über HTTPS öffnen. Bei der Fensterübertragung erhalten ausschließlich eingeladene Gäste einen Browserzugang. Der interne Spieltyp ersetzt das HTTP-Ziel. Es gibt keinen zusätzlichen Spielport. Doppel-Pong und das ganze Spielfenster erlauben einen Gast. Bei festem Split-Screen bindet der Host ein bis drei Gäste vor der ersten Einladung an individuelle Plätze. Die Zuordnung erfolgt nach der angemeldeten GameTunnel-Identität. Der Browser kann weder seinen Platz noch das zu teilende Fenster vorgeben. Die Reservierung allein gibt keinen Zugang. Erst eine manuell verschickte Einladung gewährt dem gewählten Gast Zugriff auf die aktuelle Runde. Die App des Gasts öffnet das Spiel erst nach Annahme. Beenden der Runde widerruft auch unbeantwortete Einladungen und schließt offene Streams. Die nächste Runde bekommt neue Kennungen.

Der optionale Selbsttest reserviert bei der Bestätigung genau einen Gastplatz. Eine lokale Kennung dient der Zuordnung und wird nie als Freund gespeichert. Zwei temporäre iroh-Endpunkte ohne IP-Transport verbinden sich über das aktive Relay. Die App prüft beide Gegenstellen und den gewählten Weg. Der Weiterleiter erhält nur die Freigabe dieses Spiels, keine TCP- oder UDP-Ports. Der Browser nutzt den regulären HTTPS-Tunnel für eingeladene Gäste. Nur die lokale Testfreigabe enthält eine an die Runde und deren Widerruf gebundene Funktion zum Übernehmen eines von vier Profilen. Das Ausschalten der Option, eine neue Testeinladung oder das Rundenende widerruft den vorigen Zugriff.

Der Browser bekommt JPEG-Einzelbilder über einen WebSocket und liefert die Belegung eines Gamepads zurück. Beide Richtungen laufen unabhängig. Die Profilwahl setzt Auflösung und Bildrate gemeinsam. Die Datei `stream.toml` enthält nur diese beiden Werte. Der Host wählt 15, 30 oder 60 FPS oder lässt die Bildrate je Gast anpassen. Bei 15 und 30 FPS warten höchstens zwei Bilder auf eine Quittung nach dem Dekodieren, bei 60 FPS vier. Dauert schon der schnellste gemessene Umlauf länger, sind es bis zu doppelt so viele. Der Browser gibt die Bilder im Takt des Bildschirms aus. Kommen zwei kurz nacheinander an, wartet das zweite auf die nächste Ausgabe. Bleibt der Puffer eine halbe Sekunde lang durchgehend belegt, entfällt ein Bild, damit keine dauerhafte Verzögerung entsteht. Langsame Bildbestätigungen senken die automatische Qualitätsstufe je Gast. Nach jeweils 15 schnellen Bestätigungen steigt sie um eine Stufe. Die fünf Stufen entsprechen 180p, 360p, 540p, 720p und 1080p mit 15, 15, 30, 60 und 60 FPS. Bei manueller Wahl bleibt der jeweilige Wert fest. Die vier Achsen, zwei analogen Trigger und Spieltasten passen in zwölf Bytes. Das bisherige Sieben-Byte-Format bleibt gültig. Eine kreisförmige Totzone pro Stick erhält die Richtung. Unter Last wird nur das neueste weitere Bild vorgehalten. Nach 250 ms ohne Eingabe wird das Gamepad neutral. Bei Abbruch der Freigabe endet der Datenstrom. Der Windows-Adapter verwirft zusätzlich alle Eingaben bei Fokusverlust und wartet nach dem Wechsel auf Neutralstellung.

Der Gast kann auf dem Bildkanal mit `stats` einmal pro Sekunde Weg, Netzwerkumlaufzeit und Zielwerte abrufen. Eine Kopie der Sitzung pro Einladung hält dafür die zugehörige iroh-Verbindung. Adressen und Kennungen bleiben beim Host. Dazu kommen Mittelwerte des Hosts für Spielbilder pro Sekunde, Kopieren und Komprimieren. Der Browser misst gezeichnete Bilder, die längste Lücke dazwischen und JPEG-Nutzdaten. Im Selbsttest bewertet er rund 30 Sekunden sichtbaren Stream. Eine Übernahme speichert das Profil beim Host und aktualisiert dessen App. Es gibt keine Änderung der Anmeldung oder des Spielprotokolls zwischen den Desktop-Clients.

Bei manueller Pause bleiben die Einladung und die WebSockets bestehen. Der Host leert Bildpuffer, neutralisiert Controller und verwirft alte Bildbestätigungen und Tonblöcke anhand einer fortlaufenden Nummer. Erst die Bestätigung eines neuen Bildes gibt den Controller wieder frei. Das externe Spiel bleibt unter Kontrolle des Hosts.

- `couch/pong.rs` kennt nur zwei lokale Achsen und die verstrichene Zeit. Es gibt eine Simulation auf dem Host. Beim Beitritt ersetzt das Gast-Gamepad die lokale zweite Achse. Beide Browser erhalten das Bild derselben Partie.
- Für Windows bindet der Host die Aufnahme über Windows.Graphics.Capture an ein ausdrücklich ausgewähltes Fenster. Vor dem Senden wird dessen Identität und der Fokus geprüft. Der Adapter und Pong übernehmen die gewählte Bildrate, standardmäßig 30 FPS. Die Aufnahme reagiert auf jedes neue Bild des Spiels, `pacing.rs` wählt daraus die Bilder für die Zielrate. Zwei Threads komprimieren unabhängig davon mit JPEG-Qualität 0,75. Kommen sie nicht nach, ersetzt das neueste Bild das wartende. Ein älteres Bild überholt beim Gast nie ein neueres. Die Auflösung kann der Host während der Runde zwischen 360p, 540p, 720p, 1080p und automatischer Anpassung wechseln. Standard sind maximal 1920 × 1080 Pixel im Querformat, umgekehrt im Hochformat. Kleinere Quellen behalten ihre Größe. Jedes JPEG ist auf 4 MiB begrenzt. Plätze ohne Empfänger überspringen die JPEG-Kodierung. Die App lädt VIIPER nach Zustimmung mit fester Prüfsumme und erzeugt einen virtuellen Xbox-Controller. Es gibt weder Eingriffe in den Spielprozess noch Schreibzugriffe auf Spieldateien oder Fernsteuerung von Tastatur und Maus.
- Nach expliziter Freigabe erfasst [Windows-Prozessloopback](https://learn.microsoft.com/en-us/samples/microsoft/windows-classic-samples/applicationloopbackaudio-sample/) den gemeinsamen Ton des Spielprozesses und seiner Kindprozesse. Bei einer Störung bleibt das Bild verfügbar. Es gibt keinen Rückgriff auf den Systemmix oder ein Mikrofon. Der Ton pausiert bei Fokusverlust. Die Gäste können ihn jeweils selbst einschalten. Ein eigener WebSocket unter `/sound` erfordert dieselbe Einladung und ein zufälliges Ticket des aktiven Controller-Kanals. Höchstens sechs unbestätigte Blöcke mit je 20 ms PCM (24 kHz, Mono, 16 Bit, 384 kbit/s) sind unterwegs. Nach Abbruch der Steuerverbindung verfällt das Ticket.
- Bei **Bild aufteilen** erhält nur die lokale App ein Standbild zur Auswahl. Die Rechtecke beziehen sich auf Originalpixel, müssen im Fenster liegen und dürfen einander nicht überlappen. Ändert sich die Bildgröße, endet die Übertragung. Die Aufteilung folgt keiner beweglichen Trennlinie. Die Liste beginnt beim ersten Gast (Spieler 2). Ein fehlendes Rechteck ist nur mit einer ausdrücklichen Vollbildfreigabe für dieselbe Gast-ID gültig. Für den Host gibt es weder ein Rechteck noch einen Bildstrom oder ein zusätzliches Fenster.
- Die vollständige Ansicht ist pro Gast an eine vor dem Start ausgewählte ID gebunden. Ohne diese Freigabe schneidet der Windows-Adapter ausschließlich den eigenen Bereich vor der Skalierung und JPEG-Kodierung aus. Der Maßstab richtet sich nach dem gesamten Fenster. Für explizit freigegebene vollständige Ansichten wird pro Zielgröße nur einmal kodiert. Jeder Gast hat einen eigenen Bildpuffer, WebSocket, Eingabestatus und virtuellen Controller. Eine VIIPER-Instanz stellt die Geräte bereit. XInput prüft jeden neuen Platz einzeln. Welche Figur das Spiel einem Controller zuweist, entscheidet das Spiel. Ein Abbruch der Runde beendet alle zugehörigen Datenströme.

## Wege und Relays

Das optionale eigene Heimat-Relay aus der App steht getrennt in `own-relay.toml`. Für diese Auswahl akzeptiert die App nur öffentliche HTTPS-Ziele ohne Pfad oder Zugangsdaten. Ein DNS-Filter prüft auch künftige Auflösungen. Ein kurzlebiger iroh-Endpoint mit derselben ID testet die Freigabe. Erst nach erfolgreicher Verbindung am regulären Endpoint wird gespeichert. Die Verbindung des PCs zum eigenen Relay sagt noch nichts über den tatsächlichen Weg zu einem bestimmten Freund aus.

Fällt das eigene Relay aus, kehrt die App zur jeweils aktuellen Basisliste zurück. Die gespeicherte Auswahl lässt sich erneut verbinden und wird beim nächsten Programmstart geprüft. Eine absichtlich leere Basisliste deaktiviert die Auswahl.

- iroh hält direkte Wege (IPv6, IPv4 per Hole Punching) und Relay-Wege in einer Verbindung und wechselt, ohne dass die QUIC-Verbindung abreißt.
- UPnP, NAT-PMP und PCP sind aus (iroh ohne `portmapper`).
- `relays.toml` im Konfigurationsordner, wird zur Laufzeit neu gelesen:

  ```toml
  use_defaults = true            # öffentliche n0-Relays (USA, EU, Asien)
  prefer_region = "eu-central"   # nur ein Hinweis, iroh wählt nach Antwortzeit

  [[relay]]
  url = "https://relay.example.org"
  ```

- iroh 1.7 kann eigene Transporte (`add_custom_transport`, Feature `unstable-custom-transports`). Weitere Gratis-Wege ließen sich also ohne eigene Schicht unter QUIC einhängen.

## Einstellungen

Konfigurationsordner: Windows `%APPDATA%\GameTunnel\`, macOS `~/Library/Application Support/GameTunnel/`. Die App nimmt mit `GAMETUNNEL_CONFIG_DIR` einen anderen Ordner, die CLI mit `--config-dir`.

| Datei | Inhalt |
|---|---|
| `key` | geheimer Schlüssel dieser Installation |
| `browser-https.dpapi` | optionales Zertifikat und geschützter privater Schlüssel für lokales HTTPS unter Windows |
| `host.toml` | Name, Hosten an/aus, Passwort-Schlüssel, Server, Zieladresse |
| `allowlist.toml` | angemeldete Freunde |
| `friend.toml` | gespeicherte Hosts |
| `display.toml` | lokale Anzeige der App-Version verbundener Kontakte, standardmäßig aus |
| `relays.toml` | Relay-Liste |
| `instance.lock` | Sperre gegen doppelten Start |

Vor dem Start der Host-Aufgaben müssen auch die Einstellungen des Freundes lesbar sein. TOML-Dateien werden über eine eindeutige temporäre Datei atomar ersetzt. Unter Unix haben neue Konfigurationsordner die Rechte `0700` und neu geschriebene Dateien `0600`. Der Host ersetzt eine zu weit lesbare `host.toml` beim Laden. Windows verwendet die geerbten Rechte des Profilordners.

## Spielprofile

| Spiel | Ports |
|---|---|
| Satisfactory | UDP 7777, TCP 7777, TCP 8888 |
| Minecraft Java | TCP 25565 |
| Valheim | UDP 2456–2457 |
| Factorio | UDP 34197 |
| Terraria | TCP 7777 |
| Project Zomboid | UDP 16261–16262 |
| Eigener Server | frei wählbar, z. B. `tcp:1234, udp:5678` |

Jedes Profil trägt einen Hinweis, wo die Adresse im Spiel hingehört. Die App erkennt laufende Server eines Profils (TCP-Port offen bzw. UDP-Port belegt, Satisfactory über seine Statusabfrage) und bietet sie zum Übernehmen an. Ports eines erkannten Satisfactory-Servers werden danach nicht mehr angetippt, auch nicht für andere Profile auf TCP 7777.

## Desktop-App

- **Tauri 2**, ein festes Fenster (420 × 600) mit den Reitern „Hosten“ und „Mitspielen“ und Einstellungen. Listen und Dialoge bleiben ohne sichtbare Scrollbalken bedienbar.
- **Befehle** liegen in `commands.rs`, `web.rs` und `updates.rs`. Fehler kommen als `{ kind, message }` mit deutscher Meldung. Zustände schickt die App als Ereignisse `host-status`, `friend-status`, `invite` und `update-progress`. Neue Browser-Einladungen kommen im Freundesstatus an. Die App zeigt ihr Fenster und spielt höchstens einmal in fünf Sekunden einen Systemton.
- **Typen:** `ts-rs` erzeugt beim `cargo test` die TypeScript-Typen nach `app/src/requests/generated/`.
- **Freundesliste:** `store/contacts.ts` führt die Gäste aus `host-status` und die Hosts aus `friend-status` über die ID zu einer Liste zusammen. Beide Reiter zeigen dieselbe Liste. Technisch bleibt die Freundschaft gerichtet: Nur wer in der Allowlist steht, lässt sich einladen.
- **Infobereich:** Schließen versteckt das Fenster. Das Symbol zeigt grau (nichts aktiv), grün (hostet oder mit einem Freund verbunden, der gerade hostet) oder orange (Passwort fehlt, Host weist ab). Beenden meldet bei Freunden und Hosts ab, höchstens 3 s.
- **Einladung:** Die Nachricht enthält den Link `gametunnel://join/<ID>` genau einmal. Eine neue Verbindung erfordert die Bestätigung im Dialog. Für bereits bekannte Hosts zeigt die App direkt die Verbindung. Das Eingabefeld akzeptiert auch alte Nachrichten und einzelne IDs.
- **Mitspielen** verwendet lokale Anleitungen aus `join-guide.ts`. Die App nimmt die lokale Loopback-Adresse und den ersten Spielport. Das Spielprofil bestimmt, ob ein oder zwei Felder ausgefüllt werden. Die Auswahl ändert keine anderen laufenden Verbindungen.
- **Weiterspielen** merkt sich nach Bestätigung im lokalen Speicher der Webview pro eigener Identität die Host- und Server-ID, das Spielprofil, die Loopback-Adresse und den Spielport. Die App verwendet diese Daten nur zur Auswahl und Anzeige. Verbindungsdaten kommen weiterhin aus dem aktuellen Status. Beim Entfernen der Verbindung löscht die App die zugehörigen Merkeinträge.
- **Factorio** lässt sich auf ausdrücklichen Klick starten. `factorio.rs` sucht nur in festen Windows-Installationsordnern und prüft auf Umleitungen. Vor dem Start mit `--mp-connect` prüft der Rust-Befehl Host und Server anhand des aktuellen Zustands und baut das Ziel aus der eigenen Loopback-Adresse und dem Standardport 34197/UDP. Die Oberfläche übergibt nur die beiden IDs.
- **Oberfläche:** React + TypeScript, Zustand für den Zustand, Radix für Dialoge, Motion für Übergänge, Tailwind mit semantischen Tokens aus `tokens/tokens.css`, hell und dunkel nach System. Im Browser läuft sie mit Beispieldaten (`src/dev/fake-backend.ts`, nur beim Entwickeln).
- **Sicherheit:** CSP ohne fremde Quellen, Fähigkeiten nur `core:default`. Zwischenablage und Ordner öffnen laufen über eigene Befehle in Rust.

## Verteilung

- `bash scripts/kompatibilitaet.sh` baut den aktuellen Kern und frühere Release-Tags derselben Hauptversion mit ihren jeweiligen Lockfiles. Getrennte Prozesse tauschen die Rollen und prüfen Einladungen, Anmeldung, Serverliste, TCP, kleine und große UDP-Pakete, Wiederverbindung nach Passwortwechsel und den verweigerten Wiedereintritt nach Entfernen. Der Test braucht vollständige Tags und verwendet keine öffentlichen Relays. Ohne private IPv4-Adresse entfällt lokal der Datentransporttest. In der CI schlägt die Prüfung dann fehl.
- Der Release-Job setzt sowohl den Windows-Build als auch diesen Versionsvergleich voraus. Fehlende frühere Tags aus dem Änderungsprotokoll stoppen den Lauf.
- `.github/workflows/windows.yml` baut bei jedem Push den Installer als EXE (NSIS, für den aktuellen Nutzer, ohne Admin-Rechte), als MSI (WiX, für alle Nutzer, mit Admin-Rechten) und die Kommandozeile `gametunnel-cli_<Version>_x64.exe`.
- Nur ein Push eines passenden Versions-Tags veröffentlicht die Dateien. Version und Eintrag in `CHANGELOG.md` müssen vorhanden sein. Die geschützte Umgebung `updater-signing` signiert nach beiden Prüfungen die Installer mit der zum Tag passenden Versionsnummer. Nur der letzte Job zum Veröffentlichen hat Schreibrechte.
- Die Updatesignatur ist unabhängig von der Windows-Herausgebersignatur. Windows kann beim ersten Start weiterhin warnen.

### Updates

Die installierte Windows-App (x64) verwendet den [Tauri-Updater](https://v2.tauri.app/plugin/updater/). Der Build eines Release-Tags bettet den öffentlichen Schlüssel aus der Repository-Variable `GAMETUNNEL_UPDATER_PUBLIC_KEY` ein. Fehlt der Schlüssel bei einem normalen Entwicklungsbuild oder fehlt die Installationskennung, bleibt die Update-Suche aus. Die Tauri-Befehle des Plugins haben keine Webview-Berechtigungen.

Der Store prüft beim Start sowie alle sechs Stunden, solange die App läuft. Eine manuelle Suche ist in den Einstellungen möglich. Rust ruft zuerst das [stabile Manifest](https://github.com/iannikde/gametunnel/releases/latest/download/latest.json) ab. Die App wählt anhand der Installationsart den Eintrag `windows-x86_64-nsis` oder `windows-x86_64-msi`. Sie prüft die exakte Downloadadresse passend zum eigenen Installertyp und zur Version. Die Anzeige liest die Versionshinweise als einfachen Text.

Nur nach ausdrücklicher Auswahl in `updates.toml` fragt die App zusätzlich die letzten 30 [GitHub-Releases](https://docs.github.com/en/rest/releases/releases#list-releases) ab. Aus veröffentlichten Vorabversionen mit dem Tag `vX.Y.Z-experimental.N` (N ab 1) wählt sie die höchste SemVer oberhalb der installierten und der stabilen Version. Sie ruft deren `latest.json` über einen fest vorgegebenen GitHub-Pfad ab. Stimmen Tag und Manifest nicht überein oder fällt der Zusatzkanal aus, bleibt ein stabiles Angebot verfügbar. Ein Kanalwechsel verwirft den zuvor geprüften Installer. Der Wechsel zurück zu stabil löst kein Downgrade aus.

Die Oberfläche übergibt beim Installieren die angebotene Versionsnummer und die Bestätigungen. Das Backend nutzt das zwischengespeicherte Manifest und prüft vor und nach dem Download auf aktive Verbindungen. Für Vorabversionen und Hauptversionswechsel ist eine gesonderte Zustimmung erforderlich. Der Updater prüft die Signatur der Datei und die darin gebundene Version. Der Windows-Installer beendet den laufenden Prozess direkt. Vorher trennt der Exit-Hook die Tunnel und räumt die App auf. Nach der Installation startet der Installer die App neu.

Der Workflow veröffentlicht Testversionen über [GitHub CLI](https://cli.github.com/manual/gh_release_create) mit `--prerelease --latest=false`. Nur die interne WiX-Produktversion nutzt dafür die numerische Basis X.Y.Z. App, Dateinamen, Signaturen und Manifest enthalten die vollständige SemVer.

Für die geschützte GitHub-Umgebung gelten ausschließlich Tags nach dem Muster `v*`. Die Umgebungs-Secrets `TAURI_SIGNING_PRIVATE_KEY` und `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` stehen nur dem Signierschritt zur Verfügung. `scripts/update-manifest.sh` prüft mit den Bibliotheken aus dem Lockfile beide Signaturen gegen den im Build verwendeten öffentlichen Schlüssel und erzeugt `latest.json`. Der zugehörige lokale Test läuft mit `bash scripts/update-manifest.sh --test`. Ein Release enthält die beiden Installer, je eine Signatur, die Kommandozeile und das Manifest.

## Messwerte

Gemessen 2026-12-20 auf einem Mac (M-Serie) an einem Heimanschluss in Deutschland.

- **Wegwechsel:** Automatischer Test mit lokalem Relay: Wechsel Relay → direkt nach 3 ms, eine TCP-Verbindung und ein UDP-Strom laufen durch, 0 % UDP-Verlust, längste TCP-Pause 12 ms. Echt über das Internet: Start über das Frankfurt-Relay, nach 0,1 s direkt.
- **Relay-Antwortzeit** (TCP-Aufbau): Frankfurt 23 ms, US-Ost 109 ms, US-West 203 ms, Asien 204 ms. `euc1-1.relay.n0.iroh.link` ist Frankfurt.
- **Über das Frankfurt-Relay:** UDP-Rundlauf Median 53 ms, 95 % unter 140 ms, kein Verlust. Durchsatz nur etwa 0,85 Mbit/s je Richtung; direkt ohne Grenze.
- **Offen:** Satisfactory über `127.0.0.2:7777` unter Windows, `127.0.0.N` unter Windows, Wechsel direkt → Relay im laufenden Spiel, Anteil direkter Wege an echten, verschiedenen Anschlüssen.
