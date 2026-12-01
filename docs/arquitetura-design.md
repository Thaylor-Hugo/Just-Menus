# Padrão Arquitetural e de Design — Ecossistema `Just-*-Menu`

Este documento define o padrão oficial de **arquitetura**, **concorrência**, **configuração** e **design GTK4/Wayland** que todos os menus do ecossistema (`Just-Wifi-Menu`, `Just-Bluetooth-Menu` e futuros utilitários) devem seguir.

---

## 1. Stack Tecnológica Padrão

| Camada | Tecnologia | Diretriz |
| :--- | :--- | :--- |
| Linguagem | **Rust (edition 2024)** | Zero `unwrap()`/`expect()` fora de testes; erros tratados com `Result` e mensagens amigáveis ao usuário. |
| GUI | **GTK4 + Relm4 (`SimpleComponent` + `FactoryVecDeque`)** | Arquitetura MVU (*Model-View-Update*). Listas dinâmicas usam `FactoryComponent`. |
| Wayland Overlay | **`gtk4-layer-shell`** (`Layer::Overlay`, `KeyboardMode::OnDemand`) | `GDK_BACKEND=wayland` garantido antes de inicializar o GTK quando `WAYLAND_DISPLAY` estiver ativo. |
| IPC / Sistema | **`zbus` + `tokio`** | Comunicação direta via D-Bus (System/Session Bus), sem spawn de CLIs externas (`nmcli`, `bluetoothctl`) na GUI. |
| Config & Tema | **`serde` + `toml` + GTK4 CSS** | Persistência em `~/.config/<app-name>/{config.toml,style.css}` com hot-reload em runtime. |
| CLI | **`clap` (`derive`)** | Subcomando `gui` como padrão e subcomandos de terminal (`list`, `watch`, `waybar`, ações). |
| Logs | **`tracing` + `tracing-subscriber`** | Controlado via `RUST_LOG` (padrão `warn` na CLI, `info`/`warn` na GUI). |

---

## 2. Estrutura de Diretórios Padrão

Todo projeto `Just-*-Menu` deve manter a mesma organização de módulos:

```text
Just-<Dominio>-Menu/
├── Cargo.toml
├── README.md
├── packaging/PKGBUILD
└── src/
    ├── main.rs                 # CLI (clap), setup de tracing, GDK_BACKEND e dispatch GUI/CLI
    ├── i18n.rs                 # Enum Language (Pt/En) + struct Strings estática (checada em compilação)
    ├── config/
    │   ├── mod.rs              # AppConfig (serde + #[serde(default)]), load/save, apply_css
    │   └── default_style.css   # Tema padrão com @define-color
    ├── dbus/
    │   ├── mod.rs              # Conexão D-Bus (connect_system / connect_session)
    │   ├── proxies.rs          # Traits #[zbus::proxy] fortemente tipadas
    │   └── <dominio>.rs        # Manager, Snapshot, structs de domínio, ordenação e testes unitários
    └── ui/
        ├── mod.rs              # Component principal, layer-shell, Stack e coordenação
        ├── worker.rs           # Thread dedicada tokio::runtime com select! + tokio::spawn
        ├── <item>_row.rs       # FactoryComponent expansível da lista principal
        ├── <saved>_row.rs      # FactoryComponent expansível da aba secundária
        ├── settings_page.rs    # (Recomendado) Construção/handlers da aba Personalização
        └── about_page.rs       # (Recomendado) Página Sobre padronizada
```

---

## 3. Regras Arquiteturais (Backend ↔ UI)

### 3.1. Worker Assíncrono Não-Bloqueante
* A UI **nunca** executa chamadas D-Bus síncronas ou bloqueantes na main thread do GTK.
* O worker roda em thread dedicada com `tokio::runtime::Runtime` e `tokio::select!`, ouvindo simultaneamente:
  1. Canal de comandos da UI (`mpsc::UnboundedReceiver<BackendCmd>`).
  2. Streams de sinais D-Bus (`PropertiesChanged`, `InterfacesAdded`/`Removed`, etc.) — **sem polling**.
  3. Eventos de callback do sistema (ex: `Agent1` no BlueZ).
* **Regra crítica:** qualquer operação D-Bus de longa duração (`Connect`, `Pair`, `RequestScan`, `Disconnect`, `Remove`) **deve rodar em `tokio::spawn`** (nunca diretamente no braço do `tokio::select!`), garantindo que sinais e prompts interativos continuem sendo processados sem deadlock.

### 3.2. Encerramento Limpo
* Ao fechar a janela (`EscapePressed` na página principal, `close_on_focus_loss`, ou `close-request`), enviar `BackendCmd::Shutdown(sync_tx)` e aguardar um timeout curto (ex: `500ms`) para restaurar estados temporários (parar discovery ativo, desativar visibilidade `WhileOpen`, desregistrar `Agent1`).

---

## 4. Regras de UX para `gtk4-layer-shell` (Hyprland / Wayland)

1. **Zero janelas secundárias ou popups externos:**
   * Como `close_on_focus_loss` fecha o menu ao perder foco, **nunca** usar `gtk::DropDown` (popups internos roubam foco), `gtk::Dialog` ou janelas de `ColorChooserDialog`.
   * Toda seleção múltipla deve usar `gtk::ToggleButton` inline (ex: âncoras e modos de visibilidade).
   * Toda entrada de texto/PIN/senha/color picker deve ser inline via `gtk::Revealer`.
   * Navegação entre telas usa `gtk::Stack` com `StackTransitionType::SlideLeftRight`.
2. **Única exceção controlada — Menu "3 pontinhos" (`gtk::Popover`):**
   * `connect_is_active_notify` deve verificar `was_active && !menu_popover.is_visible()` e conectar `menu_popover.connect_closed` com `idle_add_local_once` para fechar apenas se o foco tiver saído realmente da aplicação.
3. **`Esc` em dois níveis:**
   * Se `active_page != ActivePage::Main`, `Esc` volta para `ActivePage::Main`.
   * Se `active_page == ActivePage::Main`, `Esc` encerra a aplicação.
4. **Proteção de Scroll em `SpinButton`:**
   * Todo `gtk::SpinButton` dentro de `ScrolledWindow` deve usar `disable_scroll_until_focused` para impedir alteração acidental de valores ao rolar a página.

---

## 5. Padrão Visual e Design System (GTK4 CSS)

### 5.1. Geometria Padrão
* **Dimensão da janela:** `400 × 500` (`window_width = 400`, `window_height = 500`).
* **Âncora e margens padrão:** `anchor = "top-right"`, `margin_top = 10`, `margin_right = 10`, `margin_bottom = 8`, `margin_left = 8`.
* **Padding interno:** o container externo (`shell`) tem **borda e fundo** sem margem; **cada página** do `gtk::Stack` aplica `set_margin_all: 14` (ou `12`) e `set_spacing: model.config.spacing`.
* **Largura estável:** nenhuma linha ou grupo de botões deve ter largura natural maior que `~360px`, evitando que a janela mude de tamanho ao alternar de página ou de idioma (`PT` ↔ `EN`).

### 5.2. Tokens de Cor Padrão (`@define-color`)
Tema base **Catppuccin Mocha** (com presets *Tokyo Night*, *Nord* e *Gruvbox* na aba Personalização):
* `@define-color menu_bg rgba(24, 24, 37, 0.96);` (`#181825`)
* `@define-color menu_surface rgba(49, 50, 68, 0.72);` (`#313244`)
* `@define-color menu_surface_hover rgba(69, 71, 90, 0.90);`
* `@define-color menu_accent #89b4fa;`
* `@define-color menu_text #cdd6f4;`
* `@define-color menu_subtext #a6adc8;`
* `@define-color menu_danger #f38ba8;`

### 5.3. Estrutura das Páginas
1. **Página Principal (`main`):**
   * **Cabeçalho:** Título + subtítulo de status à esquerda; botões de ação rápida alinhados verticalmente ao centro (`bt-icon-btn` / `wifi-icon-btn` com ícones centralizados), switch ON/OFF, botão de idioma (`PT` / `EN`) e botão "3 pontinhos" (`view-more-symbolic`).
   * **Banner inline (`Revealer`):** inputs contextuais (senha Wi-Fi ou PIN/Passkey Bluetooth).
   * **Lista (`ScrolledWindow` + `ListBox`):** itens expansíveis (`FactoryVecDeque`) ordenados por relevância (conectados → salvos/pareados → disponíveis por força de sinal), mantendo apenas uma linha expandida por vez.
2. **Página Secundária de Gerenciamento (`saved` / `paired`):**
   * Cabeçalho com botão Voltar (`go-previous-symbolic`) + título + lista expansível de itens persistidos (mesmo offline/fora de alcance) + estado vazio centralizado.
3. **Página Personalização (`settings`):**
   * Cabeçalho com Voltar + título + botão `PT/EN`.
   * Seções em cards (`.*-about-card`): **Domínio específico** → **Aparência e Janela** (presets, cores com picker inline, geometria em 2 colunas, âncora 5 botões `↖ ↗ • ↙ ↘`, margens em 2 colunas) → **Comportamento** → **Arquivos de configuração** (Abrir `config.toml`, Abrir `style.css`, Recarregar CSS).
4. **Página Sobre (`about`):**
   * Cabeçalho com Voltar + título.
   * Card centralizado (`Align::Center`, `vexpand: true`) com ícone simbólico `48px`, nome do pacote (`CARGO_PKG_NAME`), versão (`CARGO_PKG_VERSION`), descrição centralizada, stack (`Rust • GTK4 • Relm4 • zbus • Hyprland`) e `LinkButton` para o repositório.

---

## 6. Padrão de Integração com Waybar e Hyprland

* **Toggle único no clique da Waybar:**
  ```jsonc
  "on-click": "pkill -x just-<dominio>-menu || pkill -x Just-<Dominio>-Menu || just-<dominio>-menu gui --anchor top-right --margin-top 10 --margin-right 10"
  ```
* **Estilo na Waybar (`style.css`):** módulo incluído no seletor global de largura mínima (`min-width: 25px;`) e efeito `:hover`, com `padding-left: 5px;` alinhado ao módulo `network`.
* **Atalho no Hyprland (`hyprland.conf`):** mesmo comando de toggle em `bind = $mainMod, <TECLA>, exec, ...`.
