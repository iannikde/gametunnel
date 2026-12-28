# GameTunnel

Spielserver mit Freunden teilen, ohne Portfreigabe am Router. Kostenlos, ohne Konto, quelloffen.

Du hostest Satisfactory, Minecraft oder ein anderes Spiel auf deinem PC. Deine Freunde öffnen deine Einladung in GameTunnel und geben einmal das Passwort ein. Die App zeigt für jedes Spiel, was sie wohin kopieren müssen.

## Installieren

Auf der Seite [**Releases**](https://github.com/iannikde/gametunnel/releases/latest) die Datei `GameTunnel_<Version>_x64-setup.exe` laden und starten. Admin-Rechte braucht sie nicht.

Daneben liegen ein MSI-Paket (`.msi`, installiert für alle Nutzer des PCs und braucht Admin-Rechte) und die reine Kommandozeile (`gametunnel-cli_<Version>_x64.exe`).

Windows kann beim ersten Start vor einem unbekannten Herausgeber warnen. GameTunnel hat noch kein Windows-Herausgeberzertifikat. Die App prüft heruntergeladene Updates ab 0.2.0 mit einer eigenen Tauri-Signatur.

## Updates für Windows

Ab Version 0.2 prüft die installierte Desktop-App beim Start und alle sechs Stunden, ob ein Update verfügbar ist. Unter **Einstellungen → Nach Updates suchen** kannst du die Prüfung jederzeit selbst auslösen. Die Suche fragt GitHub nach der neuesten Veröffentlichung. Deine GameTunnel-ID, Einladungen und Spielserver werden dabei nicht mitgeschickt.

Mit **Jetzt aktualisieren** lädt GameTunnel den passenden Installer und prüft Signatur und Version. Die App startet bei der Installation neu. Wenn du hostest oder verbunden bist, fragt sie vorher nach. Mit **Später** kannst du weiterspielen. Bei einer neuen Hauptversion wechselt ihr am besten gemeinsam.

Nutzt du noch 0.1.0, lade den aktuellen Installer einmal von der [Release-Seite](https://github.com/iannikde/gametunnel/releases/latest) und führe ihn aus. Für die Kommandozeile und Entwicklungsbuilds bleibt es beim manuellen Download.

### Experimentelle Updates

**Experimentelle Updates erhalten** ist standardmäßig aus. Der Schalter steht in den Einstellungen direkt unter **Nach Updates suchen**. Beim Einschalten sucht GameTunnel sofort zusätzlich nach öffentlichen Vorabversionen. Die Einstellung bleibt auf diesem PC gespeichert. Du entscheidest vor jeder Installation. Testversionen können Fehler enthalten und Verbindungen unterbrechen.

In 0.3.0 fehlt der Schalter noch. Für den Einstieg lade einmal den passenden Installer einer als **Pre-release** markierten Version aus der [Liste aller Releases](https://github.com/iannikde/gametunnel/releases). Bleibe bei deinem bisherigen Installertyp, also Setup-EXE oder MSI. Schalte danach experimentelle Updates ein, wenn du weitere Testversionen möchtest.

Beim Ausschalten wird ein offenes Testangebot verworfen. Die installierte Version bleibt erhalten. Du bekommst wieder eine Aktualisierung, sobald eine neuere stabile Version verfügbar ist.

## Server teilen (Host)

1. Starte deinen Spielserver und öffne in GameTunnel **Hosten**.
2. Klicke auf **Server übernehmen**, wenn GameTunnel dein Spiel erkennt. Sonst wähle es unter **Spiel auswählen** aus.
3. Lege ein Passwort fest und klicke auf **Hosten starten**. Damit gibst du die aufgeführten Server für deine Freunde frei.
4. Klicke auf **Einladung kopieren** und füge sie in euren Chat ein. Teile das Passwort getrennt.

Wenn du das Fenster schließt, läuft GameTunnel im Infobereich weiter. Über das Symbol kannst du es beenden.

## Mitspielen

1. Öffne den Link aus der Einladung. Falls dein Chat den Link nicht öffnet, kopiere die ganze Nachricht und füge sie unter **Mitspielen → Einladung öffnen** ein.
2. Gib beim ersten Mal das Passwort ein und klicke auf **Verbinden**. Bei mehreren Freunden oder Spielen kannst du oben in der App wechseln.
3. Folge dem angezeigten Menüweg im Spiel. Klicke in GameTunnel auf **Adresse kopieren** und füge sie mit **Strg + V** ins angegebene Feld ein. Hat das Spiel ein separates Portfeld, kopiere den Port bei Bedarf erst danach.

Lass GameTunnel beim Spielen geöffnet. Beim nächsten Start verbindet es sich automatisch.

**Freunde:** Nach einer angenommenen Einladung seht ihr euch gegenseitig in der Liste unter **Hosten** und **Mitspielen**. „Online“ heißt, dass GameTunnel bei der anderen Person läuft. „Hostet gerade“ steht dabei, wenn du dort mitspielen kannst. Nach dem Öffnen der App kann es bis zu einer Minute dauern, bis alle erscheinen. Die Freundschaft allein gibt keinen Zugriff auf Spiele. Möchtest du jemanden einladen, bei dem du bisher nur mitgespielt hast, schickst du ihm einmal deinen eigenen Link und dein Passwort. Für die gemeinsame Liste brauchen beide mindestens 0.3.1-experimental.6.

Mit **Einstellungen → Versionen anderer anzeigen** siehst du die GameTunnel-Version deiner verbundenen Freunde unter **Hosten** und **Mitspielen**. Der Schalter ist anfangs aus und betrifft nur deine Anzeige. Beide Seiten teilen ihre Version beim Verbindungsaufbau mit. Bei älteren Apps ohne Versionsangabe bleibt der gewohnte Status stehen.

**Weiterspielen:** Hast du den Server im Spiel gespeichert, klicke in GameTunnel auf **Ja, merken**. Beim nächsten Mal siehst du direkt, wo du ihn im Spiel auswählst. Bei mehreren Spielen bevorzugt GameTunnel pro Freund den zuletzt gemerkten verfügbaren Server. **Erneut einrichten** bringt die Kopierknöpfe zurück und lässt den Eintrag im Spiel unverändert.

| Spiel | Menü im Spiel | Was du kopierst |
|---|---|---|
| Satisfactory | Server-Manager → Server hinzufügen | Adresse, voreingestellten Port übernehmen |
| Minecraft Java | Mehrspieler → Server hinzufügen → Serveradresse | Einmal **Adresse kopieren**, der Port ist enthalten |
| Valheim über Steam | Spiel beitreten → Server hinzufügen | Adresse mit Port |
| Factorio | Mehrspieler → Mit Adresse verbinden | Adresse mit Port |
| Terraria | Mehrspieler → Beitreten → Server hinzufügen | Adresse und bei Bedarf Port getrennt |
| Project Zomboid | Beitreten → Favoriten → Server hinzufügen | Adresse in „IP“, Port getrennt |
| Eigenes Spiel | Mehrspielermenü | Bei einem Feld **Adresse mit Port kopieren**, bei zwei Feldern einzeln kopieren |

Bei **Valheim mit Crossplay** nutzt ihr den Beitrittscode aus Valheim. Für **Factorio** bietet GameTunnel bei erkannter Standardinstallation unter Windows auch **Factorio starten und beitreten** an.

## Browser-Spiel teilen (ab 0.3.0, experimentell)

Beide Seiten brauchen eine App mit dieser Funktion. Zum Öffnen per HTTPS wird derzeit Windows benötigt. Ältere Clients können weiterhin an normalen Spielservern teilnehmen.

1. Starte dein Spiel wie gewohnt, etwa mit `npm run dev`. Lass den Server laufen.
2. Wähle **Hosten → Browser-Spiel**. Hast du schon Spiele eingerichtet, nimm **Hinzufügen → Browser-Spiel**. Klicke auf **Suchen** und wähle die angezeigte Adresse. Du kannst auch `5173`, `localhost:5173` oder die lokale HTTP-Adresse aus deinem Terminal einfügen. Prüfe, dass es wirklich dein Spiel ist.
3. Zum Ausprobieren auf demselben PC reicht das Öffnen-Symbol beim Spiel. Für Freunde starte das Hosten. Neue Freunde verbinden sich einmal per Verbindungslink und Passwort mit dir.
4. Klicke bei einem verbundenen Freund auf **…** oder mit der rechten Maustaste auf die Zeile. Wähle beim gewünschten Spiel **Einladen**.
5. Dein Freund bekommt in GameTunnel eine Einladung mit einem kurzen Systemton. **Annehmen** startet das Spiel im Standardbrowser. Solange die Einladung gültig ist, geht das auch später unter **Mitspielen**.

Beim ersten Öffnen fragt GameTunnel, ob es ein eigenes lokales HTTPS-Zertifikat im Windows-Benutzerkonto einrichten darf. Gib deine Zustimmung nur bei deinem eigenen Einrichtungsvorgang. Bei einer Zertifikatswarnung im Browser brich ab. Unter **Einstellungen → Lokales HTTPS → Entfernen** kannst du das Zertifikat wieder löschen. Das beendet die lokalen HTTPS-Verbindungen. Du brauchst weder eine eigene Domain noch eine Änderung am Router.

**Lade nur Personen ein, denen du vertraust.** Du teilst den ganzen ausgewählten Webserver mit ihnen. Bei einem Entwicklungsserver kann das auch Quellcode, Dateien und Schnittstellen umfassen. Entferne das Spiel in GameTunnel, bevor du den Port für etwas anderes nutzt. Das Entfernen trennt laufende Verbindungen. Beim Beenden der App verfallen alle Browser-Freigaben.

Am besten funktionieren Spiele mit einer HTML-Startseite unter `/`, relativen URLs und WebSockets am selben Port. Feste Verweise auf `http://localhost:…` zeigen beim Freund auf dessen PC. Nutze dafür relative Pfade und für WebSockets den Host der aktuellen Seite mit `wss:`. Das Spiel selbst muss den Mehrspielermodus bereitstellen.

### Zu zweit ausprobieren mit Sternenjagd

Im Ordner [scripts/sternenjagd](scripts/sternenjagd) liegt ein kleines Spiel für zwei Personen. Nur der Host braucht Node.js ab Version 22. Starte im Projektordner einmalig `cd scripts/sternenjagd` und `npm ci`. Im Spielordner startet dann `npm run dev` den Server.

Öffne [das Spiel auf deinem PC](http://127.0.0.1:5173/) in **einem Tab** und teile diese Adresse über GameTunnel wie oben beschrieben. Dein Freund öffnet die Einladung. Jeder Tab belegt einen Platz. Mit einem zweiten Tab kannst du auch allein den Beitritt testen.

Fliege mit **WASD** oder den **Pfeiltasten** und drücke die **Leertaste** für einen kurzen Schub. Sobald beide da sind, beginnt die Runde bei 0:0. Wer zuerst sieben Sterne sammelt, gewinnt. Zum Beenden entferne die Freigabe und drücke im Terminal **Strg+C**.

## Direktchat (experimentell)

Klicke neben einem Freund oder Host auf die Sprechblase. Beide brauchen eine App mit Chat. Ihr könnt schreiben, solange beide online sind und sich direkt erreichen. Bei einer reinen Relay-Verbindung bleibt der Chat gesperrt. Auch bei einer direkten Spielverbindung können Router oder Firewalls den zusätzlichen UDP-Weg blockieren. Es gibt keinen Nachrichtendienst und keine Zustellung an abwesende Personen.

Die Übertragung ist Ende-zu-Ende verschlüsselt. GameTunnel speichert auf diesem PC bis zu 200 Nachrichten pro Kontakt automatisch verschlüsselt. Du brauchst kein Chat-Passwort. Damit beide Kopien so geschützt sind, verwendet auf beiden PCs mindestens 0.3.1-experimental.2.

Der Schlüssel gehört zu deinem Windows-Benutzerkonto. Wer dein angemeldetes Konto nutzen kann, kann auch deinen Chat in GameTunnel öffnen. Wenn der Schlüssel fehlt, klappt die Zustellung nicht. Die Dateien unter `chats/<ID>.gtchat` allein reichen zur Wiederherstellung auf einem neuen PC nicht aus. Die Kontakt-ID im Dateinamen bleibt sichtbar. Alte `.txt`-Verläufe aus der ersten Vorabversion bleiben unverändert und werden nicht eingelesen.

Über **Bearbeiten** löschst du einzelne Nachrichten oder den Verlauf auf deinem Gerät, auch offline. Wenn du die Person unter **Freunde** entfernst, löscht die App den lokalen Verlauf ebenfalls. Die Kopie deines Freundes und vorhandene Backups bleiben erhalten.

## Couch-Koop (experimentell)

### Auf dem Host einrichten

Nur wer ein Spielfenster teilt, braucht Windows 11 x64 und den [Treiber usbip-win2](https://github.com/vadimgrn/usbip-win2/releases/tag/v.0.9.8.1). Gäste brauchen weder diesen Treiber noch eine eigene Installation des Spiels.

- Im EXE-Setup kannst du **Couch-Koop auf diesem PC hosten** auswählen. Das Häkchen ist anfangs aus. Automatische Updates überspringen diese Auswahl.
- Auch nachträglich und bei einer MSI-Installation geht es über **Hosten → Couch-Koop → Spielfenster auswählen → Couch-Koop einrichten**.
- Der Hersteller empfiehlt einen Windows-Wiederherstellungspunkt. GameTunnel lädt nach Zustimmung rund 26 MB herunter, prüft die Datei und startet das Hersteller-Setup. Nur für den Treiber fragt Windows nach Administratorrechten. Starte den PC anschließend selbst neu. Öffne GameTunnel ohne Administratorrechte.
- Der Treiber bleibt systemweit installiert, auch wenn du GameTunnel entfernst. Du kannst ihn bei Bedarf in den Windows-Einstellungen unter **Apps → Installierte Apps → USBip** deinstallieren.

### Ein vorhandenes Spiel testen

Das Spiel muss schon lokalen Mehrspielerbetrieb mit einem zweiten Controller unterstützen. Nur der Host startet das Spiel. Der Gast bekommt das Bild im Browser und steuert ein virtuelles Xbox-Gamepad. Die Funktion braucht keine Änderung an den Spieldateien und keinen Steam-Remote-Play-Aufruf. Prüfe die Nutzungsbedingungen des jeweiligen Spiels.

- Starte das Spiel im Fenstermodus, zum Beispiel LEGO Marvel Super Heroes. Wähle **Couch-Koop → Spielfenster auswählen**. Auch minimierte Spiele stehen zur Auswahl. Prüfe den Fenstertitel. GameTunnel lässt das Spielfenster unverändert. Für die lokale Vorschau muss es sichtbar sein. Wenn du das ganze Fenster direkt teilst, beginnt die Übertragung, sobald du selbst ins Spiel wechselst. Erst bei deiner Bestätigung lädt GameTunnel [VIIPER 0.10.1](https://github.com/Alia5/VIIPER/releases/tag/v0.10.1) vorübergehend herunter und prüft die Datei. Die virtuellen Controller sind systemweit sichtbar. Lade nur vertraute Personen ein.
- Wenn deine Gäste den Ton hören sollen, schalte bei der Fensterauswahl **Spielton teilen** ein. Das gilt für diese Runde. Alle hören denselben Ton des Programms einschließlich seiner Unterprozesse. Dazu können andere Fenster desselben Programms oder ein Sprachchat im Spiel gehören. GameTunnel greift nicht auf dein Mikrofon zu.
- Bei einem gemeinsamen Bild oder einer beweglichen Trennlinie wählst du **Ganzes Fenster teilen**. Starte das Hosten, falls es noch aus ist. Wähle unter **Meine Spiele** beim Spielfenster **Einladen** und dann einen verbundenen Freund. Für feste Bildausschnitte folge der Anleitung unten.
- Wechsle ins Spiel. Dein Gast klickt auf **Annehmen**, lässt kurz beide Sticks und alle Tasten los und wählt im Browser **Controller aktivieren**. Wenn du Ton freigegeben hast und das Spiel Ton liefert, erscheint **Ton an**. Zum Beitreten kann er **Start** oder **A** ausprobieren. An der Tastatur entsprechen ihnen **Enter** und **J**. Der Gast kann ein Standard-Gamepad oder die eingeblendete Tastenbelegung verwenden.
- Bild, Spielton und Steuerung pausieren beim Wechsel in ein anderes Fenster. Mit **Beenden** in GameTunnel stoppst du die Freigabe und trennst die Controller. Alle Einladungen der Runde verfallen. Für die nächste Runde musst du erneut einladen und jeder Gast erneut annehmen. Spiele mit exklusivem Vollbild, gesperrter Aufnahme oder fehlender Erkennung nachträglich angeschlossener Controller können scheitern. Ein erfolgreicher Test mit LEGO unter Windows steht aus.

### Streamqualität und Pause

Wähle die **Streamqualität** vor dem Start oder während der Runde unter **Meine Spiele**. GameTunnel merkt sich Auflösung und Bildrate auf diesem PC. Fenster, Ausschnitte, Einladungen und die Tonfreigabe wählst du in jeder Runde neu.

| Profil | Bildgröße | Max. Bildrate |
|---|---|---|
| Datensparend | 540p | 30 FPS |
| Ausgeglichen | 720p | 60 FPS |
| Hohe Qualität | 1080p | 60 FPS |
| Automatisch | je Gast angepasst | 15 bis 60 FPS je Gast |
| Benutzerdefiniert | 360p, 540p, 720p, 1080p oder automatisch | 15, 30, 60 FPS oder automatisch |

Beim ersten Start sind 1080p und 30 FPS eingestellt. Die Bildgröße bezieht sich auf das ganze Fenster. Bei 1920 × 1080 Pixeln und 1080p bleibt eine linke Hälfte also 960 × 1080 Pixel groß, eine obere Hälfte 1920 × 540. Kleinere Quellen behalten ihre Größe. Pong hat eine feste Bildgröße von 640 × 360 Pixeln. Wie viele Bilder ankommen, hängt von Spiel, PC und Verbindung ab.

Mit **Stream pausieren** unterbrichst du Bild, Ton und Eingaben der Gäste. Dein Spielfenster bleibt unverändert. Das Spiel kann dabei weiterlaufen. Mit **Fortsetzen** und dem Wechsel zurück ins Spiel geht es für dieselben Gäste weiter. Lass vorher kurz Tasten und Sticks los.

Gäste können im Browser über das Diagrammsymbol oder **F8** die Statistik einblenden. Sie zeigt die gezeichneten Bilder pro Sekunde, die tatsächliche Bildgröße, die Datenrate der Bilder, den Verbindungsweg und dessen Ping. Die zweite Zeile zeigt, wo Bilder verloren gehen: wie viele das Spiel liefert, wie lange der Host für Aufnahme und Komprimieren braucht und die längste Lücke beim Gast. Die Bewertung ist eine Orientierung. Zum gesamten Eingabeverzug tragen auch das Spiel und die Bildverarbeitung bei.

### Gastansicht auf einem PC testen

1. Schalte in den Einstellungen unter **Pong** den Schalter **Mich selbst einladen** ein. Er ist standardmäßig aus. Für den Test allein brauchst du weder ein Host-Passwort noch einen zweiten PC.
2. Starte eine Couch-Koop-Runde. Bei **Bild aufteilen** weist du **Ich (Relay-Test)** einen Gastplatz zu. Für einen Test ohne Treiber kannst du zusätzlich **Pong** einschalten und den ersten Spieltab geöffnet lassen.
3. Wähle unter **Meine Spiele → Einladen** den Eintrag **Ich (Relay-Test)** und bestätige mit **Annehmen**. Richte auf Nachfrage lokales HTTPS ein.
4. Bei einem Spielfenster stellst du den Browser daneben oder auf einen zweiten Monitor und wechselst selbst ins Spiel. Solange das Spiel im Hintergrund ist, pausiert die Aufnahme. Lass den Test-Tab sichtbar.
5. Nach rund 30 Sekunden mit laufendem Bild siehst du die Durchschnittswerte. Mit **Empfehlung übernehmen** gilt das Profil für die aktuelle Runde und für künftige Streams. Du kannst auch **Erneut testen** wählen. Nur der eigene Testgast kann eine Empfehlung übernehmen.

Der Stream läuft tatsächlich über das aktive Relay und benötigt sowohl Upload als auch Download. Er bildet die Verbindung zu einem entfernten Freund nur näherungsweise ab. Das Relay muss die beiden temporären Test-IDs zulassen. Ohne erreichbares Relay startet der Test nicht. Schalte **Mich selbst einladen** wieder aus, um den Test zu trennen, oder beende die Runde.

### Split-Screen mit persönlichen Einladungen

1. Stelle im Spiel eine feste Aufteilung ein. Starte das Hosten und lass deine Freunde in GameTunnel beitreten. Wähle das Spielfenster und dann **Bild aufteilen**.
2. Wähle zwei bis vier Plätze inklusive dir. Du spielst auf Platz 1. Ordne jedem weiteren Platz einen verbundenen Freund zu. Das Spiel muss so viele lokale Spieler unterstützen und auf dem Host muss pro Gast ein Xbox-Controllerplatz frei sein.
3. Für einen Ausschnitt lässt du **Ganzes Bild** aus. Schalte es für einzelne Gäste ein oder wähle bei mehreren Gästen **Allen das ganze Bild zeigen**. Diese Gäste sehen das vollständige Spielfenster, auch in Menüs. Die Controller bleiben getrennt. Wenn alle das ganze Bild sehen, entfällt das Zeichnen.
4. Öffne **Lokale Vorschau**. Du siehst ein Standbild des ganzen Spielfensters. Nur Gäste mit Ausschnitt bekommen einen Rahmen. Wähle eine Vorlage oder lösche die Rahmen mit dem Radierer und zeichne die gewünschten Bereiche selbst ein. Du spielst direkt im unveränderten Spielfenster.
5. Prüfe über **Weiter** die Zuordnung und bestätige **Runde starten**. Damit reservierst du die Plätze. Lade danach unter **Meine Spiele → Einladen** jeden Gast einzeln ein. Wer annimmt, sieht das für ihn freigegebene Bild und steuert einen eigenen Controller. Wechsle ins Spiel. Lasst die Gäste in Platzreihenfolge beitreten und prüft die Zuordnung der Figuren im Spiel.

Im Browser füllt **Vollbild** bei beiden Varianten die verfügbare Fläche, ohne das Bild zu verzerren. Über den kleinen Knopf unten rechts oder mit **Esc** kommst du zurück.

Die Ausschnitte bleiben auch in Menüs und Zwischensequenzen an derselben Stelle. Die Auflösung in GameTunnel kannst du jederzeit ändern. Ändert sich die Größe des Spielfensters auf dem Host, stoppt die Übertragung. Beende dann die Runde und richte die Ausschnitte neu ein. Das Standbild für die Einrichtung bleibt auf deinem PC. Wer nur einen Ausschnitt bekommt, kann die Freigabe im Browser nicht selbst erweitern.

## Eigenes Relay verbinden (optional)

Spielt ihr **direkt**, braucht ihr dafür keinen Server. Nur wenn die Verbindung über ein Relay läuft und das Bild stockt, kann ein eigener Server in eurer Nähe helfen. Die öffentlichen [iroh-Relays haben variable Durchsatzgrenzen](https://docs.iroh.computer/relays/rate-limiting).

1. Eine Person richtet ein [iroh-Relay](https://docs.iroh.computer/iroh-services/relays/self-hosted) mit öffentlichem Hostnamen und gültigem HTTPS-Zertifikat ein. Wer einen Server mietet, bezahlt ihn beim Anbieter. Beschränkt den Zugang über die [Freigabeliste des Relays](https://github.com/n0-computer/iroh/blob/main/iroh-relay/README.md) auf eure vollständigen GameTunnel-IDs aus den Einstellungen.
2. Unter **Einstellungen → Eigenes Relay verbinden** auf beiden PCs denselben Hostnamen eingeben und **Verbinden** wählen. Eine Adresse wie `relay.example.org` genügt. Die Anmeldeseite des Anbieters, Zugangsdaten und TURN-Server eignen sich dafür nicht.
3. **Trennen** stellt die bisherige Relay-Auswahl wieder her. Ein gemieteter Server läuft beim Anbieter weiter. Auch bei Ausfall fällt GameTunnel auf die bisherige Auswahl zurück. Die gespeicherte Adresse kannst du erneut verbinden oder entfernen.

## Häufige Fragen

**Müssen alle dieselbe GameTunnel-Version haben?** Für normale Spielserver könnt ihr mit 0.1.0, 0.2.0 und 0.3.0 in beiden Rollen zusammenspielen. Browser-Spiele benötigen auf beiden Seiten mindestens 0.3.0. Für die Sicherheitskorrekturen empfehlen wir allen die aktuelle Version. Die Spielversionen selbst müssen zueinander passen.

**Was kostet das?** Nichts. Verbindungen laufen direkt zwischen euren PCs. Klappt das nicht, helfen kostenlose öffentliche Relays von [n0](https://www.iroh.computer/) (dem Team hinter iroh) aus.

**Wer kann beitreten?** Der Tunnel ist auch über ein Relay Ende-zu-Ende verschlüsselt. Wer dein Passwort kennt, kann sich anmelden und die freigegebenen Ports nutzen. Der Host speichert dafür einen abgeleiteten Schlüssel. Das Passwort selbst wird weder gespeichert noch übertragen. Als Anzeigename ist „Spieler“ voreingestellt. Du kannst ihn in den Einstellungen ändern.

**Wie entziehe ich jemandem den Zugriff?** Ändere zuerst das Passwort und entferne dann die Person unter „Freunde“. Das trennt auch laufende Verbindungen. Andere bereits zugelassene Freunde behalten ihren Zugang. Wer das aktuelle Passwort kennt, kann sich erneut anmelden.

**Muss ich am Router etwas einstellen?** Nein. GameTunnel nutzt weder Portfreigabe noch UPnP.

**Es ist langsam.** Läuft die Verbindung über ein Relay (siehe „Verbindungsdetails“), ist der Durchsatz begrenzt. Fürs Spielen reicht das meist, der erste Download eines großen Spielstands dauert länger. Oft wechselt die Verbindung nach kurzer Zeit auf direkt, ohne dass das Spiel abbricht.

**Meine Server laufen auf einem anderen PC im Heimnetz.** In den Einstellungen (Zahnrad) die LAN-Adresse dieses PCs eintragen. Ohne nutzbare Zieladresse pausiert das Hosten. Loopback-Adressen wie `127.0.0.1` sind für normale TCP- und UDP-Server beim Host gesperrt. Die lokale Adresse zum Einfügen ins Spiel beim Freund bleibt unverändert. Browser-Spiele laufen immer auf dem Host-PC selbst.

**Geht Minecraft Bedrock oder eine Konsole?** Nein, noch nicht.

## Kommandozeile

Dieselben Funktionen gibt es als `gametunnel.exe`, etwa für einen dedizierten Server ohne Fenster:

```
gametunnel host --profile satisfactory --password
gametunnel join <Host-ID> --password
```

Mit `--password` fragt GameTunnel nach dem Start verdeckt nach dem Passwort. Gib es nie direkt im Befehl an. Für Skripte kann ein Passwortmanager die erste Zeile über eine Pipe an `--password-stdin` liefern (UTF-8, bis 4096 Bytes). Bei der nächsten Anmeldung genügt `gametunnel join <Host-ID>`.

`gametunnel --help` zeigt alle Befehle. App und Kommandozeile teilen sich die Einstellungen und laufen nicht gleichzeitig.

## Selbst bauen

Rust (stabil), Node.js und pnpm, unter Windows zusätzlich die Tauri-Voraussetzungen (Visual Studio Build Tools, WebView2).

```
pnpm --dir app install
pnpm --dir app tauri dev                       # App zum Entwickeln
pnpm --dir app tauri build --bundles nsis      # Windows-Installer
cargo build --release -p gametunnel-cli        # Kommandozeile
```

Zum Prüfen dienen `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test` und `pnpm --dir app check`. Mit vollständigen Release-Tags prüft `bash scripts/kompatibilitaet.sh` beide Spielrichtungen gegen ältere Versionen derselben Hauptversion. Den Aufbau beschreibt [docs/architektur.md](docs/architektur.md).

### Optionaler Controller-Test für Windows 11 (x64)

Mit `cargo run --locked --release -p gametunnel-controller-test` lässt sich ein zweiter Spieler lokal testen. Dieser Hardwaretest läuft separat. Nur der Host des Spielfensters und der Hardwaretest brauchen den Treiber.

Der Test prüft zuerst, ob der Treiber [usbip-win2](https://github.com/vadimgrn/usbip-win2/releases/tag/v.0.9.8.1) verfügbar ist. Die Installation bleibt dir überlassen. Nach Bestätigung lädt das Programm [VIIPER 0.10.1](https://github.com/Alia5/VIIPER/releases/tag/v0.10.1) und [C-Dogs SDL 2.5.0](https://github.com/cxong/cdogs-sdl/releases/tag/2.5.0) von GitHub, prüft die SHA-256-Summen und startet beide aus einem temporären Ordner. Der virtuelle Xbox-Controller ist für Windows systemweit sichtbar. Nur wenn das gestartete Spiel im Vordergrund ist, werden die sechs Spieltasten auf den Controller übertragen.

Wähle zwei Spieler, drücke zuerst **X**, dann **U**. Bewege Spieler 1 mit den Pfeiltasten und Spieler 2 mit **I/J/K/L**. **U** bestätigt, **O** geht zurück. Schließe das Spiel für die Auswertung. Der Test entfernt den Controller, der separat installierte Treiber bleibt bestehen.

## Lizenz

Wahlweise MIT oder Apache-2.0, siehe [LICENSE](LICENSE). GameTunnel baut auf [iroh](https://github.com/n0-computer/iroh) und [Tauri](https://tauri.app/).
