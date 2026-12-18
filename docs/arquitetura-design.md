# Padrão Arquitetural e de Design — Ecossistema `Just-*-Menu` (Monorepo)

Este documento define o padrão oficial de **arquitetura**, **concorrência**, **configuração em camadas**, **UX** e **design GTK4/Wayland** do monorepo **Just-My** (`Cargo Workspace`), compartilhado por `just-wifi-menu`, `just-bluetooth-menu`, `just-battery-menu` e futuros menus (`volume`, `notificações`, etc.).

---

## 1. Stack Tecnológica Padrão

| Camada | Tecnologia | Diretriz |
| :--- | :--- | :--- |
| Linguagem | **Rust (edition 2024)** | Zero `unwrap()`/`expect()` fora de testes; erros tratados com `Result` e mensagens amigáveis ao usuário. |
| GUI | **GTK4 + Relm4 `0.10.0` (`SimpleComponent` + `FactoryVecDeque`)** | Arquitetura MVU (*Model-View-Update*). Listas dinâmicas usam `FactoryComponent`. |
| Wayland Overlay | **`gtk4-layer-shell`** (`Layer::Overlay`, `KeyboardMode::OnDemand`) | `GDK_BACKEND=wayland` garantido antes de inicializar o GTK quando `WAYLAND_DISPLAY` estiver ativo. |
| IPC / Sistema | **`zbus` + `tokio`** | Comunicação direta via D-Bus (System/Session Bus) ou sysfs quando aplicável, evitando spawn de CLIs externas (`nmcli`, `bluetoothctl`, `brightnessctl`, `powerprofilesctl`) na GUI. |
| Config & Tema | **`serde` + `toml` + GTK4 CSS** | Cascata global (`~/.config/just-menus/`) + override por menu (`~/.config/just-<dominio>-menu/`). |
| CLI | **`clap` (`derive`)** | Subcomando `gui` como padrão e subcomandos de terminal (`list`, `status`, `watch`, `waybar`, ações). |
| Logs | **`tracing` + `tracing-subscriber`** | Controlado via `RUST_LOG`. |

---

## 2. Estrutura do Monorepo (Cargo Workspace)

```text
Just-My/
├── AGENTS.md                         # Guia rápido e regras obrigatórias para agentes de código
├── Cargo.toml                        # Workspace + dependências compartilhadas
├── Cargo.lock                        # Lockfile único do workspace
├── README.md
├── packaging/
│   ├── PKGBUILD                      # Split package (pacotes individuais + meta-pacote just-menus)
│   ├── 99-ideapad-conservation.rules # Regra udev opcional (Lenovo IdeaPad conservation_mode)
│   └── install-conservation-udev.sh  # Instalador opcional com sudo para a regra udev
├── docs/
│   └── arquitetura-design.md         # Este documento
└── crates/
    ├── just-menu-core/               # Biblioteca compartilhada (linkada estaticamente em cada binário)
    │   ├── Cargo.toml
    │   └── src/
    │       ├── lib.rs
    │       ├── config.rs             # CoreConfig, load_cascaded, save_local, save_global_core, apply_css, sanitize_color
    │       ├── default_style.css     # Tema base unificado (.just-* + compatibilidade .wifi-* / .bt-*)
    │       ├── i18n.rs               # Language (Pt/En) e ThemePreset (Catppuccin, TokyoNight, Nord, Gruvbox)
    │       ├── layer_shell.rs        # configure_layer_shell, apply_layer_anchor, setup_close_handlers
    │       └── widgets.rs            # rgba_to_hex, disable_scroll_until_focused, open_file_safe, open_uri_safe
    ├── just-wifi-menu/               # Binário independente: just-wifi-menu
    │   ├── Cargo.toml
    │   └── src/
    │       ├── main.rs
    │       ├── i18n.rs
    │       ├── config/mod.rs         # AppConfig { #[serde(flatten)] core: CoreConfig, ... }
    │       ├── dbus/{mod.rs, proxies.rs, wifi.rs}
    │       └── ui/{mod.rs, network_row.rs, saved_row.rs}
    ├── just-bluetooth-menu/          # Binário independente: just-bluetooth-menu
    │   ├── Cargo.toml
    │   └── src/
    │       ├── main.rs
    │       ├── i18n.rs
    │       ├── config/mod.rs         # AppConfig { #[serde(flatten)] core: CoreConfig, ... }
    │       ├── dbus/{mod.rs, proxies.rs, agent.rs, bluetooth.rs}
    │       └── ui/{mod.rs, device_row.rs, paired_row.rs}
    └── just-battery-menu/            # Binário independente: just-battery-menu
        ├── Cargo.toml
        └── src/
            ├── main.rs
            ├── i18n.rs
            ├── config/mod.rs         # AppConfig { #[serde(flatten)] core: CoreConfig, ... }
            ├── backend/{mod.rs, backlight.rs, battery.rs, conservation.rs, power.rs}
            └── ui/mod.rs
```

> [!NOTE]
> `crates/just-wifi-menu/` e `crates/just-bluetooth-menu/` ainda mantêm arquivos `packaging/PKGBUILD`, `.gitignore` e `README.md` legados da importação pré-monorepo. O empacotamento oficial do workspace fica em [`packaging/PKGBUILD`](../packaging/PKGBUILD).

### Regras para Criar um Novo Menu (`crates/just-<dominio>-menu`)
1. Adicionar `"crates/just-<dominio>-menu"` em `members` no [`Cargo.toml`](../Cargo.toml) raiz.
2. Usar `just-menu-core.workspace = true` e reutilizar `CoreConfig`, `load_cascaded`, `apply_css`, `configure_layer_shell`, `apply_layer_anchor`, `setup_close_handlers`, `rgba_to_hex`, `disable_scroll_until_focused`, `open_file_safe` e `open_uri_safe`.
3. Estender `AppConfig` com `#[serde(flatten)] pub core: CoreConfig` + `Deref<Target = CoreConfig>` + `DerefMut` para manter compatibilidade com configurações planas em TOML.
4. **Isolar argumentos da CLI do GTK:** em `run_gui`, sempre chamar `app.with_args(vec!["just-<dominio>-menu".to_string()]).run::<...>(config)` (ou `vec![]`). Sem isso, o `GtkApplication` rejeita flags do `clap` (`--anchor`, `--margin-top`, etc.) com `Unknown option --anchor` e encerra sem abrir a janela.
5. Adicionar o novo subpacote no split package [`packaging/PKGBUILD`](../packaging/PKGBUILD) com apenas as suas `depends` específicas e listá-lo no meta-pacote `just-menus`.
6. Atualizar `README.md` e este documento.

---

## 3. Customização em Camadas (Global + Exclusiva por Menu)

### 3.1. Cascata de `config.toml` (`just_menu_core::config::load_cascaded`)
A resolução de configuração mescla tabelas TOML nesta ordem de prioridade:
1. `T::default()` embutido no código.
2. `~/.config/just-menus/config.toml` *(opcional — preferências compartilhadas do ecossistema)*.
3. `~/.config/just-<dominio>-menu/config.toml` *(override exclusivo do menu + opções de domínio)*.

Na aba **Personalização**, o botão **"Aplicar estilo/layout a todos os menus (just-menus)"** grava `config.core` em `~/.config/just-menus/config.toml`.

### 3.2. Cascata de CSS (`just_menu_core::config::apply_css`)
1. `DEFAULT_CSS` embutido em `just-menu-core` (`PRIORITY_APPLICATION`).
2. `~/.config/just-menus/style.css` se existir (`PRIORITY_APPLICATION + 25`).
3. `~/.config/just-<dominio>-menu/style.css` se existir (`PRIORITY_APPLICATION + 50`).
4. CSS dinâmico gerado a partir do `CoreConfig` resolvido (`PRIORITY_USER`).

---

## 4. Regras Arquiteturais (Backend ↔ UI)

* **Worker Assíncrono Não-Bloqueante:** a UI nunca bloqueia a main thread do GTK. O worker roda em thread dedicada com `tokio::runtime::Runtime` e `tokio::select!`.
* **Operações longas ou bloqueantes fora do loop:** chamadas D-Bus lentas (`Pair`, `Connect`, `Disconnect`, `Remove`, `RequestScan`) devem rodar em `tokio::spawn` (nunca bloqueando o `tokio::select!`), e I/O síncrono de subprocesso/sysfs com possível espera (como `conservation::set_conservation`) deve usar `tokio::task::spawn_blocking`.
* **Sincronização de widgets sem feedback loop:** controles como `gtk::Scale` e `gtk::Switch` atualizados a partir de snapshots do backend devem usar uma flag `Rc<Cell<bool>>` (`syncing_ui`) para evitar disparar comandos de volta ao worker.
* **Encerramento Limpo:** `BackendCmd::Shutdown` restaura estados temporários (parar scan, desativar visibilidade `WhileOpen`, desregistrar `Agent1`) antes de encerrar.

---

## 5. Regras de UX e Padrão de Telas para `gtk4-layer-shell`

1. **Zero popups externos:** nunca usar `gtk::DropDown`, `gtk::Dialog` ou `ColorChooserDialog`. Seleções múltiplas usam `gtk::ToggleButton` inline; inputs/pickers usam `gtk::Revealer` com `gtk::ColorChooserWidget`; navegação usa `gtk::Stack` (`SlideLeftRight`).
2. **Header padrão da página principal:**
   - Esquerda: título (com ícone/spinner/subtítulo de status conforme o domínio).
   - Direita: controles rápidos de domínio (ex.: scan, switch ligar/desligar), botão de idioma **`PT`/`EN`**, menu de opções **3 pontinhos (`gtk::MenuButton`)** e botão de fechar **`X` (`window-close-symbolic`)**.
3. **Popover de 3 pontinhos (`MenuButton`):**
   - Contém **somente navegação** entre páginas (ex.: subpáginas do domínio, `Personalização`, `Sobre`).
   - **Não** colocar seletor de idioma, `Abrir config.toml`, `Abrir style.css` nem `Fechar` dentro desse popover.
   - Gerenciado por `just_menu_core::layer_shell::setup_close_handlers`.
4. **Página `Personalização` (`settings`) padronizada:**
   Organizada em cards (`.just-about-card` / equivalentes), nesta ordem lógica:
   - **Aparência:** presets rápidos (`2×2`: Catppuccin, Tokyo Night, Nord, Gruvbox), cores (primária / superfície com picker inline), raio / espaçamento / padding.
   - **Janela e posição:** âncora (`↖ ↗ • ↙ ↘`) e margens (`T / D / B / E`).
   - **Comportamento:** opções específicas do domínio + `Fechar ao perder foco`.
   - **Arquivos:** `Abrir config.toml` e `Abrir style.css` lado a lado (via `open_file_safe`), `Recarregar CSS` e botão primário **`Aplicar estilo/layout a todos os menus (just-menus)`**.
5. **Página `Sobre` (`about`):**
   - Card centralizado (`Align::Center`, `vexpand: true`), ícone simbólico `48px`, nome do pacote, versão, descrição centralizada, stack e `LinkButton` usando `open_uri_safe`.
6. **`Esc` em dois níveis:** se `active_page != Main`, volta para `Main`; se `active_page == Main`, fecha o menu.
7. **Proteção de Scroll em `SpinButton`:** todo `SpinButton` dentro de `ScrolledWindow` usa `just_menu_core::widgets::disable_scroll_until_focused`.

---

## 6. Padrão Visual e Design System

* **Janela padrão:** `400 × 500`, `anchor = "top-right"`, `margin_top = 10`, `margin_right = 10`, `margin_bottom = 8`, `margin_left = 8`.
* **Padding interno:** `shell` contém borda e fundo; cada página do `gtk::Stack` aplica `set_margin_all: 14` (ou `12`) e `set_spacing: model.config.spacing`.
* **Largura estável:** grupos de botões usam `2×2` ou `5` ícones curtos (`↖ ↗ • ↙ ↘`) para nunca estourar `400px` nem redimensionar ao alternar `PT` ↔ `EN`.
* **Classes CSS unificadas:** novos menus **devem** usar `.just-*` (`.just-menu-window`, `.just-menu-shell`, `.just-row`, `.just-about-card`, `.just-menu-popover`, `.just-popover-btn`, etc.) para compatibilidade automática com `~/.config/just-menus/style.css`.

---

## 7. Integração com Waybar e Hyprland

> [!WARNING]
> No Linux, `/proc/<pid>/comm` trunca o nome do processo em **15 caracteres**. Por isso `pkill -x` funciona para `just-wifi-menu` (14 chars), mas **não** casa com `just-battery-menu` (17 chars) nem `just-bluetooth-menu` (19 chars). Para nomes com mais de 15 caracteres, prefira `pkill -f "just-<dominio>-menu gui"`.

* **Toggle na Waybar:**
  ```jsonc
  "on-click": "pkill -f 'just-<dominio>-menu gui' || just-<dominio>-menu gui --anchor top-right --margin-top 10 --margin-right 10"
  ```
* **Atalho no Hyprland (`hyprland.conf`):** mesmo comando de toggle em `bind = $mainMod, <TECLA>, exec, ...`.
