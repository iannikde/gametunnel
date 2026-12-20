# GameTunnel

Spielserver mit Freunden teilen, ohne Portfreigabe am Router. Kostenlos, ohne Konto, quelloffen.

Du hostest Satisfactory, Minecraft oder ein anderes Spiel auf deinem PC. Deine Freunde installieren dasselbe Programm, geben deine ID und dein Passwort ein und sehen deine Server. Die Adresse kopieren sie mit einem Klick ins Spiel.

## Installieren

Auf der Seite [**Releases**](https://github.com/iannikde/gametunnel/releases/latest) die Datei `GameTunnel_<Version>_x64-setup.exe` laden und starten. Admin-Rechte braucht sie nicht.

Daneben liegen ein MSI-Paket (`.msi`, installiert für alle Nutzer des PCs und braucht Admin-Rechte) und die reine Kommandozeile (`gametunnel-cli_<Version>_x64.exe`).

Windows warnt beim ersten Start, weil die Dateien noch nicht signiert sind: **Weitere Informationen → Trotzdem ausführen**.

## Server teilen (Host)

1. GameTunnel öffnen, Reiter **Hosten**.
2. **Passwort** festlegen.
3. **+ Server**: Spiel aus der Liste wählen. Läuft der Server schon, schlägt GameTunnel ihn selbst vor.
4. **Einladung kopieren** und an Freunde schicken. Das Passwort sagst du ihnen getrennt.

Schließen lässt GameTunnel im Infobereich weiterlaufen. Grün heißt: du hostest oder bist mit einem Host verbunden. Orange heißt: es fehlt etwas, etwa Passwort oder Server. Beenden über das Symbol.

## Mitspielen (Freund)

1. GameTunnel öffnen, Reiter **Mitspielen**, **Host hinzufügen**.
2. Die Einladung einfügen (oder nur die ID) und das Passwort eingeben. Ein Klick auf den Link in der Einladung öffnet den Dialog schon ausgefüllt.
3. Beim Server auf **Kopieren** klicken und die Adresse im Spiel einfügen. Wo genau, steht unter jedem Server.

Ab dem zweiten Mal braucht es kein Passwort mehr.

| Spiel | Wo die Adresse hingehört |
|---|---|
| Satisfactory | Server-Manager → Server hinzufügen (nicht „Spiel beitreten“) |
| Minecraft Java | Mehrspieler → Server hinzufügen → Serveradresse |
| Valheim | Spiel starten → Beitreten → IP hinzufügen |
| Factorio | Mehrspieler → Über Adresse verbinden |
| Terraria | Mehrspieler → Über IP beitreten |
| Project Zomboid | Beitreten → Server hinzufügen, IP und Port eintragen |
| Eigener Server | dort, wo das Spiel eine Server-IP verlangt |

## Häufige Fragen

**Was kostet das?** Nichts. Verbindungen laufen direkt zwischen euren PCs. Klappt das nicht, helfen kostenlose öffentliche Relays von [n0](https://www.iroh.computer/) (dem Team hinter iroh) aus.

**Wer kann beitreten?** Der Tunnel ist auch über ein Relay Ende-zu-Ende verschlüsselt. Wer dein Passwort kennt, kann sich anmelden und die freigegebenen Ports nutzen. Der Host speichert dafür einen abgeleiteten Schlüssel. Das Passwort selbst wird weder gespeichert noch übertragen. Als Anzeigename ist „Spieler“ voreingestellt. Du kannst ihn in den Einstellungen ändern.

**Wie entziehe ich jemandem den Zugriff?** Ändere zuerst das Passwort und entferne dann die Person unter „Freunde“. Das trennt auch laufende Verbindungen. Andere bereits zugelassene Freunde behalten ihren Zugang. Wer das aktuelle Passwort kennt, kann sich erneut anmelden.

**Muss ich am Router etwas einstellen?** Nein. GameTunnel nutzt weder Portfreigabe noch UPnP.

**Es ist langsam.** Läuft die Verbindung über ein Relay (steht unter dem Host als „über Relay“), ist der Durchsatz begrenzt. Fürs Spielen reicht das meist, der erste Download eines großen Spielstands dauert länger. Oft wechselt die Verbindung nach kurzer Zeit auf direkt, ohne dass das Spiel abbricht.

**Meine Server laufen auf einem anderen PC im Heimnetz.** In den Einstellungen (Zahnrad) die LAN-Adresse dieses PCs eintragen. Ohne nutzbare Zieladresse pausiert das Hosten. Loopback-Adressen wie `127.0.0.1` sind beim Host gesperrt. Die lokale Adresse zum Einfügen ins Spiel beim Freund bleibt unverändert.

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

Prüfen: `cargo fmt --check`, `cargo clippy --all-targets`, `cargo test`, `pnpm --dir app check`. Den Aufbau beschreibt [docs/architektur.md](docs/architektur.md).

## Lizenz

Wahlweise MIT oder Apache-2.0, siehe [LICENSE](LICENSE). GameTunnel baut auf [iroh](https://github.com/n0-computer/iroh) und [Tauri](https://tauri.app/).
