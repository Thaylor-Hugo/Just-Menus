# Just-Bluetooth-Menu

Menu de gerenciamento de Bluetooth leve, rápido e customizável para **Hyprland / Wayland**, escrito em **Rust** com **GTK4**, **Relm4**, **gtk4-layer-shell** e **zbus** (comunicação direta com o BlueZ `org.bluez` via D-Bus).

---

## Funcionalidades

* **Overlay nativo Wayland (`wlr-layer-shell`):** abre ancorado no canto da barra (ex: `top-right` perto do ícone da Waybar) sem entrar no tiling, fechando com `Esc` ou ao clicar fora.
* **Atualização em tempo real via D-Bus:** escuta sinais do `org.bluez` (`InterfacesAdded`, `InterfacesRemoved`, `PropertiesChanged`) sem polling.
* **Pareamento integrado (`org.bluez.Agent1`):** confirmação numérica (*Passkey*), PIN e autorização direto em um banner inline dentro do menu (sem popups externos que fariam o `layer-shell` perder foco).
* **Visibilidade (`Discoverable`) configurável:**
  * **Visível ao abrir menu** *(padrão)*: ativa visibilidade ao abrir e desativa ao fechar.
  * **Sempre visível**, **Invisível** ou **Temporário** (timeout configurável em segundos).
* **Gerenciamento completo:**
  * Ligar/desligar adaptador (`Powered`), iniciar/parar busca (`StartDiscovery` / `StopDiscovery`).
  * Conectar, desconectar, parear, marcar como **Confiável (`Trusted`)**, **Bloquear (`Blocked`)**, **Renomear (`Alias`)** dispositivos pareados e o próprio adaptador, e **Esquecer (`RemoveDevice`)**.
  * Indicador de bateria (`org.bluez.Battery1`), força do sinal (`RSSI`), endereço MAC com botão copiar e perfis suportados.
* **Aba Dispositivos Pareados:** lista todos os dispositivos pareados (mesmo offline/fora de alcance).
* **Aba Personalização ao vivo:** idioma (**Português / English**), paletas rápidas (*Catppuccin*, *Tokyo*, *Nord*, *Gruvbox*), cores hex, arredondamento, espaçamento, posição (`anchor`), margens, comportamento e reload de CSS.

---

## Dependências (Arch / CachyOS)

```bash
sudo pacman -S gtk4 gtk4-layer-shell bluez bluez-utils rust
```

---

## Como compilar e instalar

```bash
# Executar em modo desenvolvimento (abre a GUI)
cargo run

# Compilar binário otimizado
cargo build --release
./target/release/Just-Bluetooth-Menu
```

### Instalação no Arch / CachyOS via `PKGBUILD`

```bash
cd packaging
makepkg -si
```

Após instalar, o comando `just-bluetooth-menu` fica disponível em `/usr/bin/just-bluetooth-menu`.

---

## Uso via CLI

```bash
just-bluetooth-menu list
just-bluetooth-menu power <on|off>
just-bluetooth-menu scan --duration 5
just-bluetooth-menu discoverable <on|off|temp> [--timeout 120]
just-bluetooth-menu rename "<Novo Nome>" [--device <MAC_ou_nome>]
just-bluetooth-menu connect <MAC_ou_nome>
just-bluetooth-menu disconnect <MAC_ou_nome>
just-bluetooth-menu pair <MAC_ou_nome>
just-bluetooth-menu remove <MAC_ou_nome>
just-bluetooth-menu trust <MAC_ou_nome> <on|off>
just-bluetooth-menu block <MAC_ou_nome> <on|off>
just-bluetooth-menu waybar
just-bluetooth-menu watch
```

---

## Integração com Waybar e Hyprland

### Opção 1 — Módulo nativo `"bluetooth"` da Waybar (Recomendado)

```jsonc
"bluetooth": {
    "format": "󰂯",
    "format-connected": "󰂱 {device_alias}",
    "format-connected-battery": "󰂱 {device_alias} {device_battery_percentage}%",
    "format-disabled": "󰂲",
    "format-off": "󰂲",
    "tooltip-format": "{controller_alias}\t{controller_address}\n{num_connections} conectado(s)",
    "tooltip-format-connected": "{controller_alias}\n{device_enumerate}",
    "tooltip-format-enumerate-connected": "{device_alias} ({device_battery_percentage}%)",
    "on-click": "pkill -x just-bluetooth-menu || just-bluetooth-menu gui --anchor top-right --margin-top 10 --margin-right 10"
}
```

### Opção 2 — Módulo `"custom/bluetooth"` com o subcomando `waybar`

```jsonc
"custom/bluetooth": {
    "exec": "just-bluetooth-menu waybar",
    "return-type": "json",
    "on-click": "pkill -x just-bluetooth-menu || just-bluetooth-menu gui --anchor top-right --margin-top 10 --margin-right 10"
}
```

### Atalho no `hyprland.conf`

```ini
bind = $mainMod, B, exec, pkill -x just-bluetooth-menu || just-bluetooth-menu gui --anchor top-right --margin-top 10 --margin-right 10
```

---

## Configuração e Tema

Na primeira execução da GUI, os arquivos padrão são criados automaticamente em:

* `~/.config/just-bluetooth-menu/config.toml`
* `~/.config/just-bluetooth-menu/style.css` (dica: use `GTK_DEBUG=interactive cargo run` para inspecionar widgets e classes CSS ao vivo)
