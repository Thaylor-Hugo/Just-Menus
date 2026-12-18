#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RULE_SRC="$SCRIPT_DIR/99-ideapad-conservation.rules"
RULE_DEST="/etc/udev/rules.d/99-ideapad-conservation.rules"
SYSFS_PATH="/sys/bus/platform/drivers/ideapad_acpi/VPC2004:00/conservation_mode"

if [[ ! -f "$RULE_SRC" ]]; then
    echo "Erro: arquivo não encontrado: $RULE_SRC" >&2
    exit 1
fi

echo "Instalando regra udev em $RULE_DEST (requer sudo)..."
sudo install -Dm644 "$RULE_SRC" "$RULE_DEST"
sudo udevadm control --reload-rules
sudo udevadm trigger --subsystem-match=platform

# Aplica permissões imediatamente na sessão atual, se o arquivo existir
if [[ -e "$SYSFS_PATH" ]]; then
    sudo chgrp wheel "$SYSFS_PATH"
    sudo chmod 664 "$SYSFS_PATH"
    echo "Permissões aplicadas em $SYSFS_PATH."
fi

echo "Pronto! O modo conservação no just-battery-menu agora funciona sem sudo."
