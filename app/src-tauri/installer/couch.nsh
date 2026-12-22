; Die App kennt die Treiberversion, prüft den Download und fordert nur
; für das Hersteller-Setup Administratorrechte an. Das EXE-Setup bleibt
; im Benutzerkonto. Tauri fügt diesen Hook direkt vor der Abschlussseite ein.
!macro NSIS_HOOK_PREFINISHPAGE
  Var CouchChoice

  ; Die Tauri-Sprachdateien folgen erst nach den Seiten. Die Windows-Sprachcodes
  ; 1031 (Deutsch) und 1033 (Englisch) sind schon hier verfügbar.
  LangString CouchTitle 1031 "Couch-Koop einrichten"
  LangString CouchTitle 1033 "Set up couch co-op"
  LangString CouchHint 1031 "GameTunnel ist installiert. Dieser Schritt ist freiwillig."
  LangString CouchHint 1033 "GameTunnel is installed. This step is optional."
  LangString CouchOption 1031 "Couch-Koop auf diesem PC hosten"
  LangString CouchOption 1033 "Host couch co-op on this PC"
  LangString CouchPurpose 1031 "Nur wer ein Spielfenster oder einen Split-Screen teilt, braucht den virtuellen Controller. Du kannst ihn auch später in GameTunnel einrichten."
  LangString CouchPurpose 1033 "Only the person sharing a game window or split screen needs the virtual controller. You can also set it up later in GameTunnel."
  LangString CouchDetails 1031 "Bei Auswahl lädt GameTunnel den Treiber usbip-win2 0.9.8.1 für x64 (26 MB), prüft ihn und installiert ihn für alle Benutzer. Windows fragt nach Administratorrechten."
  LangString CouchDetails 1033 "If selected, GameTunnel downloads and verifies the usbip-win2 0.9.8.1 x64 driver (26 MB) and installs it for all users. Windows will ask for administrator permission."
  LangString CouchRestart 1031 "Der Anbieter empfiehlt, vorher einen Wiederherstellungspunkt anzulegen. Starte Windows danach selbst neu. Der Treiber bleibt auch nach dem Entfernen von GameTunnel installiert."
  LangString CouchRestart 1033 "The provider recommends creating a restore point first. Restart Windows yourself afterwards. The driver stays installed even if you uninstall GameTunnel."
  LangString CouchBusy 1031 "Controller wird eingerichtet …"
  LangString CouchBusy 1033 "Setting up the controller …"
  LangString CouchRebootHint 1031 "Der Treiber ist installiert. Starte Windows neu, bevor du ein Spielfenster teilst."
  LangString CouchRebootHint 1033 "The driver is installed. Restart Windows before sharing a game window."
  LangString CouchUnavailable 1031 "Die Einrichtung konnte nicht starten. Versuche es später in GameTunnel unter Couch-Koop."
  LangString CouchUnavailable 1033 "Setup could not start. Try again later in GameTunnel under Couch co-op."

  Page custom CouchPage CouchLeave
  Function CouchPage
    ; Keine zusätzliche Seite, kein App-Aufruf bei /S, /P oder /UPDATE.
    ${If} ${Silent}
    ${OrIf} $PassiveMode = 1
    ${OrIf} $UpdateMode = 1
      Abort
    ${EndIf}
    ClearErrors
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --check-couch-driver' $0
    ; Nur Code 10 bestätigt einen fehlenden Treiber. Bei einem Fehler,
    ; vorhandenem Gerät oder ausstehendem Neustart die Seite überspringen.
    ${If} ${Errors}
    ${OrIf} $0 != 10
      ClearErrors
      Abort
    ${EndIf}

    nsDialogs::Create 1018
    Pop $0
    ${If} $0 == error
      Abort
    ${EndIf}
    !insertmacro MUI_HEADER_TEXT "$(CouchTitle)" "$(CouchHint)"
    ${NSD_CreateCheckbox} 0 0 100% 14u "$(CouchOption)"
    Pop $CouchChoice
    ${NSD_Uncheck} $CouchChoice
    ${NSD_CreateLabel} 0 22u 100% 32u "$(CouchPurpose)"
    Pop $0
    ${NSD_CreateLabel} 0 58u 100% 36u "$(CouchDetails)"
    Pop $0
    ${NSD_CreateLabel} 0 99u 100% 40u "$(CouchRestart)"
    Pop $0
    nsDialogs::Show
  FunctionEnd

  Function CouchLeave
    ${NSD_GetState} $CouchChoice $0
    ${If} $0 == ${BST_CHECKED}
      ${NSD_Uncheck} $CouchChoice
      EnableWindow $CouchChoice 0
      ${NSD_SetText} $CouchChoice "$(CouchBusy)"
      ClearErrors
      ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --install-couch-driver' $0
      ; Startfehler des Aufrufs meldet NSIS, Treiberfehler die App.
      ${If} ${Errors}
        ClearErrors
        MessageBox MB_OK|MB_ICONEXCLAMATION "$(CouchUnavailable)"
      ${ElseIf} $0 = 3010
        MessageBox MB_OK|MB_ICONINFORMATION "$(CouchRebootHint)"
      ${EndIf}
    ${EndIf}
  FunctionEnd
!macroend
