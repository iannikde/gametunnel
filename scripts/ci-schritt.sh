#!/usr/bin/env bash
# Führt einen CI-Schritt aus und meldet bei einem Fehler die letzten 40 Ausgabezeilen als GitHub-Annotation (auch ohne Anmeldung lesbar).
# Aufruf: scripts/ci-schritt.sh <Befehl> [Argumente …]
set -uo pipefail

log="$(mktemp)"
"$@" 2>&1 | tee "$log"
status=${PIPESTATUS[0]}

if [ "$status" -ne 0 ]; then
  esc="$(printf '\033')"
  # Farbcodes und Wagenrückläufe entfernen, % und Zeilenumbrüche für Workflow-Befehle kodieren.
  message="$(tail -n 40 "$log" | sed -e "s/${esc}\[[0-9;]*[A-Za-z]//g" -e 's/\r//g' -e 's/%/%25/g' | awk 'BEGIN { ORS = "%0A" } { print }')"
  echo "::error title=Fehlgeschlagen (Exit ${status})::${message}"
fi

rm -f "$log"
exit "$status"
