# Just-My (Ecossistema `Just-*-Menu`)

Monorepo em **Cargo Workspace** reunindo os menus de controle para **Hyprland / Wayland / Waybar** escritos em **Rust**, **GTK4**, **Relm4**, **gtk4-layer-shell** e **zbus**.

## Estrutura do Workspace

* [`crates/just-menu-core`](crates/just-menu-core) — Biblioteca compartilhada (configuração em cascata, tema CSS, `gtk4-layer-shell`, proteção de scroll em `SpinButton`, handlers de foco/`Esc` e presets).
* [`crates/just-wifi-menu`](crates/just-wifi-menu) — Menu Wi-Fi via `NetworkManager` D-Bus (`just-wifi-menu`).
* [`crates/just-bluetooth-menu`](crates/just-bluetooth-menu) — Menu Bluetooth via `BlueZ` D-Bus com `Agent1` (`just-bluetooth-menu`).
* [`crates/just-battery-menu`](crates/just-battery-menu) — Menu de bateria, perfil de energia, modo conservação e brilho via `UPower`, `power-profiles-daemon` e `logind` D-Bus (`just-battery-menu`).
* [`docs/`](docs) — Padrão arquitetural e de design ([arquitetura-design.md](docs/arquitetura-design.md)).
* [`AGENTS.md`](AGENTS.md) — Guia rápido e regras obrigatórias para agentes de código.
* [`packaging/PKGBUILD`](packaging/PKGBUILD) — Split package Arch/CachyOS (`just-wifi-menu`, `just-bluetooth-menu`, `just-battery-menu`, `just-menus`).

## Customização em Camadas (Global + Exclusiva)

1. **Global do ecossistema (opcional):** `~/.config/just-menus/config.toml` e `~/.config/just-menus/style.css` — qualquer ajuste aqui (cores, idioma, bordas, margens, âncora) aplica-se a todos os menus.
2. **Exclusiva por menu:** `~/.config/just-wifi-menu/`, `~/.config/just-bluetooth-menu/` e `~/.config/just-battery-menu/` — sobrescrevem apenas o que for específico daquele menu.

Na aba **Personalização** de qualquer menu, o botão **"Aplicar estilo/layout a todos os menus (just-menus)"** grava suas preferências visuais atuais em `~/.config/just-menus/config.toml`.

## Compilação e Instalação

```bash
# Compilar e testar todo o workspace
cargo test --workspace
cargo build --release --workspace

# Instalar apenas um menu ou todos
cargo install --path crates/just-wifi-menu
cargo install --path crates/just-bluetooth-menu
cargo install --path crates/just-battery-menu
```

## Opcional: Modo Conservação sem `sudo` (Lenovo IdeaPad)

Para notebooks Lenovo IdeaPad com suporte a `conservation_mode`, você pode instalar opcionalmente a regra `udev` que libera escrita para o grupo `wheel` (dispensando `sudo` no `just-battery-menu`):

```bash
./packaging/install-conservation-udev.sh
```

O arquivo da regra fica em [`packaging/99-ideapad-conservation.rules`](packaging/99-ideapad-conservation.rules).
