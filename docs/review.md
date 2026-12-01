# Revisão Técnica — `Just-Wifi-Menu` & `Just-Bluetooth-Menu`

Esta revisão analisa os dois projetos irmãos ([Just-Wifi-Menu](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu) e [Just-Bluetooth-Menu](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu)) sob os aspectos de **segurança**, **arquitetura/concorrência**, **consistência de design/UX** e **qualidade de código**, listando problemas reais encontrados e recomendações práticas.

---

## 1. Segurança e Robustez

### 1.1. Validação incompleta em `sanitize_color` (Ambos)
* **Onde:** [Just-Wifi-Menu/src/config/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/src/config/mod.rs#L242-L249) e [Just-Bluetooth-Menu/src/config/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/config/mod.rs#L254-L261).
* **Achado:** A função verifica apenas `starts_with('#')` e comprimento (`4 | 7 | 9`), sem validar se os caracteres seguintes são hexadecimais (`c.is_ascii_hexdigit()`). Um `config.toml` editado incorretamente pode injetar tokens inválidos ou quebrar o parser CSS do GTK.
* **Correção:** Validar `trimmed[1..].chars().all(|c| c.is_ascii_hexdigit())`.

### 1.2. Escaping parcial de JSON no subcomando `waybar` (`Just-Bluetooth-Menu`)
* **Onde:** [Just-Bluetooth-Menu/src/main.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/main.rs#L510-L521).
* **Achado:** `json_escape` escapa `\`, `"` e `\n`, mas não escapa `\r`, `\t` nem caracteres de controle ASCII (`< 0x20`). Como o `Alias` de dispositivos Bluetooth externos vem de broadcast remoto não confiável, um nome contendo `\r` ou caracteres de controle pode gerar JSON inválido na Waybar.
* **Correção:** Escapar `\r`, `\t` e filtrar/escapar qualquer char `< ' '` (`\u{00XX}`), ou usar `serde_json` se já estiver disponível.

### 1.3. `unsafe { std::env::set_var("GDK_BACKEND", "wayland") }` (Ambos)
* **Onde:** [Just-Wifi-Menu/src/main.rs](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/src/main.rs#L81-L85) e [Just-Bluetooth-Menu/src/main.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/main.rs#L134-L138).
* **Achado:** Em Rust edition 2024, `std::env::set_var` é `unsafe` porque não é thread-safe se houver outras threads lendo variáveis de ambiente. Hoje a chamada ocorre antes de iniciar threads/GTK, o que é seguro, mas falta comentário `// SAFETY:` documentando essa invariante para evitar regressões futuras (ex: se alguém iniciar `tokio` antes de `launch_gui`).

### 1.4. `Command::new("xdg-open")` na página About (Ambos)
* **Onde:** [Just-Wifi-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/src/ui/mod.rs#L1170-L1175) e [Just-Bluetooth-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/ui/mod.rs#L1299-L1304).
* **Achado:** Dispara processo externo `xdg-open` diretamente via `std::process::Command` em vez de usar `gtk::UriLauncher::new(REPO_URL).launch(...)`, que é nativo do GTK4/portal Wayland e não depende de binário externo no `PATH`.

### 1.5. Auto-aprovação de `AuthorizeService` (`Just-Bluetooth-Menu`)
* **Onde:** [Just-Bluetooth-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/ui/mod.rs#L2199-L2208).
* **Achado:** Quando `auto_trust_on_pair = true`, `AuthorizeService` aprova automaticamente serviços de dispositivos já pareados. É o comportamento desejado para evitar spam de popups em celulares/fones, mas vale garantir nos comentários e testes que `RequestConfirmation`, `RequestPinCode` e `RequestPasskey` **nunca** sejam auto-aprovados.

---

## 2. Arquitetura, Concorrência e Performance

### 2.1. `src/ui/mod.rs` monolítico em ambos os projetos
* **Achado:** `Just-Wifi-Menu/src/ui/mod.rs` tem **2.323 linhas** e `Just-Bluetooth-Menu/src/ui/mod.rs` tem **2.557 linhas**, concentrando componente principal, worker `tokio`, páginas secundárias (`Settings`, `About`, `Paired`/`Saved`), helpers de `layer-shell` e formatação no mesmo arquivo.
* **Recomendação:** Dividir em `src/ui/{mod.rs, worker.rs, settings_page.rs, about_page.rs}` mantendo `mod.rs` apenas com a orquestração do `SimpleComponent`.

### 2.2. `tokio::select!` bloqueante no `Just-Wifi-Menu`
* **Onde:** [Just-Wifi-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/src/ui/mod.rs#L1985).
* **Achado:** Enquanto o `Just-Bluetooth-Menu` já isola operações longas (`Pair`, `Connect`, `Disconnect`, `Remove`) via `tokio::spawn` (`spawn_device_op`), o `Just-Wifi-Menu` ainda aguarda operações D-Bus de conexão/scan diretamente dentro do braço do `tokio::select!`, travando a entrega de eventos em tempo real durante a negociação Wi-Fi.
* **Recomendação:** Aplicar o mesmo padrão `tokio::spawn` do `Just-Bluetooth-Menu` no worker do `Just-Wifi-Menu`.

### 2.3. Reconstrução total da `FactoryVecDeque` a cada sinal D-Bus (Ambos)
* **Onde:** `rebuild_device_lists` ([Just-Bluetooth-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/ui/mod.rs#L1794-L1826)) e equivalente no `Just-Wifi-Menu`.
* **Achado:** A cada `PropertiesChanged` (por exemplo, atualização contínua de RSSI durante scan), `guard.clear()` + `push_back(...)` recria toda a árvore de widgets das linhas. Isso gera trabalho desnecessário de layout no GTK4 e pode fechar edições inline em andamento (como renomear `Alias` ou digitar senha).
* **Recomendação:** Fazer **atualização incremental** (atualizar o modelo da linha existente ou aplicar um debounce de ~150 ms nos eventos de sinal quando `renaming == false`).

### 2.4. Dependência `zbus` com feature `blocking` sem uso (Ambos)
* **Onde:** [Just-Wifi-Menu/Cargo.toml](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/Cargo.toml#L17) e [Just-Bluetooth-Menu/Cargo.toml](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/Cargo.toml#L17).
* **Achado:** Ambos habilitam `features = ["blocking"]` no `zbus`, mas todo o código é `async` sobre `tokio`. Remover a feature reduz dependências e tempo de compilação.

---

## 3. Pontos de Melhoria e Correções de Design/UX

### 3.1. Seletor de adaptador hardcoded na UI (`Just-Bluetooth-Menu`)
* **Onde:** [Just-Bluetooth-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/ui/mod.rs#L597-L618).
* **Achado:** Quando há mais de 1 adaptador (`snapshot.adapters.len() > 1`), o botão exibe apenas o primeiro adaptador e envia `AppMsg::SelectAdapter("hci0".to_string())` hardcoded, em vez de listar botões (`ToggleButton`s) dinâmicos para cada adaptador em `snapshot.adapters`.

### 3.2. Campo `editor` e escolha de aplicativo divergentes entre os menus
* **Onde:** [Just-Bluetooth-Menu/src/config/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/config/mod.rs#L27) vs [Just-Wifi-Menu/src/ui/mod.rs](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/src/ui/mod.rs#L1863-L1880).
* **Achado:** `Just-Wifi-Menu` implementa um seletor inline de aplicativos (`app_chooser_list`) usando `config.editor`; `Just-Bluetooth-Menu` usa `gtk::FileLauncher` nativo do sistema e mantém `pub editor: String` em `AppConfig` sem uso.
* **Recomendação:** Padronizar ambos com `gtk::FileLauncher` (mais simples e nativo no Wayland/portals) ou ambos com o mesmo seletor inline, removendo campos mortos de `AppConfig`.

### 3.3. Estado `busy` ausente na aba `Paired Devices` (`Just-Bluetooth-Menu`)
* **Onde:** [Just-Bluetooth-Menu/src/ui/paired_row.rs](file:///home/thaylor/Projects/Just-My/Just-Bluetooth-Menu/src/ui/paired_row.rs).
* **Achado:** `DeviceRow` desabilita os botões de ação enquanto `self.busy == true`, mas `PairedRow` não recebe `busy`, permitindo cliques repetidos em Conectar/Desconectar/Esquecer.

### 3.4. Limpeza de `status_message` / feedback temporário (Ambos)
* **Achado:** Mensagens como `"MAC copiado!"`, `"CSS recarregado!"` ou erros de conexão permanecem visíveis até outra ação acontecer. Um timer curto (`glib::timeout_add_seconds_local_once(3, ...)`) para limpar feedbacks informativos melhora a clareza do cabeçalho.

### 3.5. Inconsistência de versão no `PKGBUILD` do `Just-Wifi-Menu`
* **Onde:** [Just-Wifi-Menu/packaging/PKGBUILD](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/packaging/PKGBUILD#L3) (`pkgver=0.1.0`) vs [Just-Wifi-Menu/Cargo.toml](file:///home/thaylor/Projects/Just-My/Just-Wifi-Menu/Cargo.toml#L3) (`version = "1.0.0"`).

### 3.6. Cobertura de testes unitários
* `Just-Wifi-Menu`: 5 testes passando (`cargo test`).
* `Just-Bluetooth-Menu`: 2 testes passando (`cargo test`). Faltam testes para `friendly_service_name`, `friendly_bluez_error`, `find_device_path` e `json_escape`.
