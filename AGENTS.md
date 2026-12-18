# AGENTS.md — Just-My (`Just-*-Menu` Monorepo)

Guia direto para agentes trabalhando neste repositório. Para arquitetura completa, classes CSS e decisões de design, consulte [`docs/arquitetura-design.md`](docs/arquitetura-design.md).

## Visão Geral do Repositório

Cargo Workspace (Rust edition 2024) com menus GTK4 + Relm4 `0.10.0` + `gtk4-layer-shell` + `zbus` para Hyprland / Wayland / Waybar:

- `crates/just-menu-core/` — Biblioteca compartilhada (`config`, `i18n`, `layer_shell`, `widgets`, `default_style.css`).
- `crates/just-wifi-menu/` — Menu Wi-Fi (`NetworkManager` D-Bus).
- `crates/just-bluetooth-menu/` — Menu Bluetooth (`BlueZ` D-Bus + `Agent1`).
- `crates/just-battery-menu/` — Menu de bateria, brilho, perfil de energia e modo conservação (`UPower`, `logind`, `power-profiles-daemon`, sysfs IdeaPad ACPI).
- `packaging/` — Split package oficial (`PKGBUILD`) e regra `udev` opcional para modo conservação (`99-ideapad-conservation.rules`, `install-conservation-udev.sh`).

> Nota: `crates/just-wifi-menu/` e `crates/just-bluetooth-menu/` ainda contêm `packaging/` e `README.md` legados pré-monorepo. O `PKGBUILD` oficial é o da raiz (`packaging/PKGBUILD`).

## Regras Obrigatórias

1. **Reutilize `just-menu-core`:**
   - Config em cascata: `AppConfig` com `#[serde(flatten)] pub core: CoreConfig`, `Deref`/`DerefMut`, carregado via `core_cfg::load_cascaded(APP_DIR)` e salvo via `save_local` / `save_global_core`.
   - CSS em cascata: `core_cfg::apply_css(APP_DIR, &config.core)`.
   - Layer shell e fechamento: `configure_layer_shell`, `apply_layer_anchor`, `setup_close_handlers`.
   - Helpers de UI: `rgba_to_hex`, `disable_scroll_until_focused`, `open_file_safe`, `open_uri_safe`.
   - Novos menus devem usar exclusivamente classes CSS `.just-*` (evite criar novos prefixos).

2. **Sempre isole args da CLI do `RelmApp`:**
   ```rust
   let app = RelmApp::new("dev.thaylor.Just<Dominio>Menu");
   app.with_args(vec!["just-<dominio>-menu".to_string()])
       .run::<App>(config);
   ```
   Sem `.with_args(...)`, o GTK rejeita flags do `clap` (`--anchor`, `--margin-*`) e fecha com `Unknown option`.

3. **Padrão de Header, Popover e Personalização (todos os menus):**
   - **Header principal:** título (+ ícone/status/controles rápidos do domínio), botão de idioma **`PT`/`EN`**, `MenuButton` de **3 pontinhos**, botão **`X` (`window-close-symbolic`)**.
   - **Popover de 3 pontinhos:** apenas navegação (`Personalização`, `Sobre`, páginas secundárias do domínio). **Não** coloque idioma, `Abrir config.toml`, `Abrir style.css` ou `Fechar` aqui.
   - **Página `Personalização`:** organizada em cards (`.just-about-card`):
     1. Aparência (presets 2×2, cores com picker inline, raio/espaço/padding)
     2. Janela e posição (âncora `↖ ↗ • ↙ ↘`, margens T/D/B/E)
     3. Comportamento (opções do domínio + fechar ao perder foco)
     4. Arquivos (`Abrir config.toml` + `Abrir style.css`, `Recarregar CSS`, `Aplicar estilo/layout a todos os menus (just-menus)`)

4. **UX para `gtk4-layer-shell`:**
   - Zero popups externos (`gtk::DropDown`, `gtk::Dialog`, `ColorChooserDialog`).
   - Todo `gtk::SpinButton` dentro de `ScrolledWindow` precisa de `disable_scroll_until_focused`.
   - `Esc` em dois níveis: volta para `Main` se estiver em subpágina; fecha a janela se já estiver em `Main`.

5. **Concorrência e qualidade:**
   - Zero `unwrap()`/`expect()` fora de testes.
   - Nunca bloqueie a main thread do GTK nem o braço do `tokio::select!` (use `tokio::spawn` / `tokio::task::spawn_blocking`).
   - Ao sincronizar `gtk::Scale`/`gtk::Switch` a partir do backend, proteja contra feedback loop (`syncing_ui: Rc<Cell<bool>>`).
   - Em `SimpleComponent` do Relm4 `0.10.0`, use `fn update(...)` (não `update_with_view`).

6. **Waybar / `pkill`:**
   - No Linux, `/proc/<pid>/comm` trunca em 15 chars (`just-battery-menu` = 17, `just-bluetooth-menu` = 19). Prefira `pkill -f 'just-<dominio>-menu gui'` em comandos de toggle.

## Checklist para Novo Menu

1. Criar `crates/just-<dominio>-menu/` seguindo os moldes acima.
2. Adicionar membro em `Cargo.toml` raiz.
3. Adicionar subpacote em `packaging/PKGBUILD` e incluí-lo em `package_just-menus`.
4. Atualizar `README.md` e `docs/arquitetura-design.md`.

## Verificação e Instalação

```bash
# Testes de todo o workspace
cargo test --workspace

# Instalar um menu modificado em ~/.cargo/bin/
cargo install --path crates/just-<dominio>-menu --locked --force
```

## Onde Encontrar Mais Detalhes

- Arquitetura, cascata de config/CSS e design system: [`docs/arquitetura-design.md`](docs/arquitetura-design.md)
- API compartilhada: [`crates/just-menu-core/src/`](crates/just-menu-core/src/)
- Referência mais enxuta de menu novo: [`crates/just-battery-menu/`](crates/just-battery-menu/)
- Referência com `FactoryVecDeque` e listas D-Bus: [`crates/just-wifi-menu/`](crates/just-wifi-menu/) e [`crates/just-bluetooth-menu/`](crates/just-bluetooth-menu/)
