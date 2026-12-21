<h1 align="center">
  <img src="assets/logo.svg" alt="Logo do WinRust Refork" width="80" valign="middle"> WinRust Refork
</h1>

<p align="center">
  <img alt="Windows 10 e 11, x64" src="https://img.shields.io/badge/Windows-10%20%7C%2011%20x64-087f88?style=flat-square&logo=windows&logoColor=white&labelColor=071558">
  <img alt="Escrito em Rust, edição 2024" src="https://img.shields.io/badge/Rust-2024%20edition-087f88?style=flat-square&logo=rust&logoColor=white&labelColor=071558">
  <img alt="Licença MIT ou Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%7C%20Apache--2.0-087f88?style=flat-square&labelColor=071558">
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><img alt="Última versão" src="https://img.shields.io/github/v/release/naufalalamsyah453/winrust-refork?style=flat-square&label=release&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/releases"><img alt="Downloads de todas as versões" src="https://img.shields.io/github/downloads/naufalalamsyah453/winrust-refork/total?style=flat-square&color=087f88&labelColor=071558"></a>
  <a href="https://github.com/naufalalamsyah453/winrust-refork/stargazers"><img alt="Estrelas no GitHub" src="https://img.shields.io/github/stars/naufalalamsyah453/winrust-refork?style=flat-square&color=087f88&labelColor=071558"></a>
</p>

<p align="center">
  <sub><a href="README.md">English</a> · <a href="README.ru.md">Русский</a> · <a href="README.ja.md">日本語</a> · Português (Brasil) · <a href="README.zh.md">简体中文</a></sub>
</p>

<h2 align="center">Sua área de trabalho do Windows, refeita em Rust.</h2>

<p align="center">
  A barra de tarefas, o Iniciar, o Explorador de Arquivos, as Configurações, o Gerenciador de Tarefas e a Pesquisa do Windows, refeitos como pequenos programas nativos desenhados na GPU, e mais um terminal nosso. Sem .NET, sem WebView: toda janela abre em dezenas de milissegundos, todas seguem o mesmo design, claro ou escuro, e tudo o que o instalador muda volta com um botão.
</p>

<h3 align="center"><a href="https://github.com/naufalalamsyah453/winrust-refork/releases/latest"><ins>Baixar o WinRust Refork</ins></a> &nbsp;·&nbsp; <a href="#instalação"><ins>Instalação</ins></a> &nbsp;·&nbsp; <a href="#recursos"><ins>Fazer o tour →</ins></a></h3>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/hero-light.webp">
    <img src="docs/screenshots/hero.webp" width="960" alt="O Iniciar do WinRust Refork cobrindo a tela: três áreas de trabalho no topo, o campo de busca, abas de apps, uma grade de apps com pastas, os arquivos abertos por último e a barra embaixo">
  </picture>
</p>

<p align="center"><sub>Todas as imagens desta página são desenhadas pelos próprios programas, sem janela, a partir dos dados de demonstração (<a href="scripts/readme-shots.py">scripts/readme-shots.py</a>), e seguem o tema do seu GitHub.</sub></p>

> [!WARNING]
> O WinRust Refork desliga a Pesquisa do Windows, esconde a barra de tarefas e pode substituir o Explorer como shell. O exe não tem assinatura de código, então o SmartScreen vai avisar. Um ponto de restauração é criado antes da instalação se a Proteção do Sistema estiver ativa, e toda mudança é desfeita na desinstalação, mas teste primeiro num PC reserva ou numa VM.
>
> **Baixe somente pelo [GitHub Releases](https://github.com/naufalalamsyah453/winrust-refork/releases).** O WinRust Refork não tem site: `winrust.com` não é nosso.

## Recursos

<table>
<tr>
<td width="50%" valign="middle">

### O Iniciar em tela cheia

Aperte Win e o Iniciar ocupa a tela: suas áreas de trabalho no topo, uma busca por apps, arquivos e configurações, e abas de apps que você mesmo monta. Solte um app sobre outro para criar uma pasta.

[Código →](plugins/topbar/src/ui/start_panel.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/start-light.webp"><img src="docs/screenshots/start.webp" width="100%" alt="O Iniciar enquanto você escolhe os apps de uma aba chamada Craft: uma grade de apps, oito deles marcados, o campo de busca acima e um botão Done"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Uma barra do seu jeito

Escolha Classic, Floating ou Dock, na borda de baixo, da esquerda ou da direita de cada monitor, e arraste os fixados para reordenar. Sobre um vídeo em tela cheia, pare o ponteiro na borda e ela aparece.

[Código →](plugins/topbar)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/bar-light.webp"><img src="docs/screenshots/bar.webp" width="100%" alt="O painel de configurações da barra aberto sobre a barra flutuante: os formatos Classic, Floating e Dock, cinco cores de destaque, claro, escuro ou automático, e linhas para o idioma, a posição da barra e organizar as janelas"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Configurações rápidas

Wi-Fi, Bluetooth, luz noturna, som, o que está tocando e a bateria ficam a um clique na barra. Arraste um bloco para onde quiser; o painel lembra a ordem.

[Código →](plugins/topbar/src/ui/quick_popup.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/quick-light.webp"><img src="docs/screenshots/quick.webp" width="100%" alt="Configurações rápidas sobre a ponta direita da barra, com o bloco Dark style levantado e levado à segunda posição enquanto os outros escurecem"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Um terminal em blocos

Cada comando volta como um bloco com a pasta, o branch, o código de saída e uma sugestão "Did you mean". Divida a janela em painéis, busque na saída e ache qualquer ação na paleta (Ctrl+Shift+P).

[Código →](plugins/rust-term)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/terminal-light.webp"><img src="docs/screenshots/terminal.webp" width="100%" alt="O Terminal dividido em dois painéis: à esquerda, blocos de git status, de um build do cargo com um aviso e de um comando que falhou com a sugestão Did you mean cargo test; à direita, o htop no seu próprio painel"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Gerenciador de arquivos

Navegue em abas com painel de visualização, abra um .zip como pasta e copie milhares de arquivos pequenos cerca de sete vezes mais rápido que o motor do Explorer. Ele também pode desenhar a sua área de trabalho.

[Números →](#números)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/explorer-light.webp"><img src="docs/screenshots/explorer.webp" width="100%" alt="O gerenciador de arquivos na pasta Imagens, com as unidades e o espaço livre à esquerda e a prévia da foto selecionada à direita"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Configurações

Mude resolução, escala e HDR, troque o dispositivo de som, entre no Wi-Fi e pareie Bluetooth conferindo o código antes de conectar. Uma mudança de tela volta sozinha em 15 segundos se você não a mantiver.

[Código →](plugins/rust-settings)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/settings-light.webp"><img src="docs/screenshots/settings.webp" width="100%" alt="A página Bluetooth das Configurações perguntando se o celular mostra o mesmo código de seis dígitos antes de parear, com os botões Cancel e Codes match"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Gerenciador de Tarefas

Veja os processos agrupados por app com CPU, memória, disco, rede e GPU, encerre uma árvore inteira e descubra qual app de inicialização atrasou o boot, e em quanto. Ctrl+Shift+Esc abre.

[Código →](plugins/rtaskmgr-win32)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-light.webp"><img src="docs/screenshots/taskmgr.webp" width="100%" alt="A página Processos do Gerenciador de Tarefas: apps agrupados com uso de CPU, memória, disco, rede e GPU, e um aviso sobre um processo sem assinatura acima da lista"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Velocidade

Troque para Jogo ou Trabalho e os serviços em segundo plano que você não usa param, voltando quando você troca de volta. Cada ajuste é opcional e a desinstalação o desfaz.

[O que muda →](#o-que-muda-no-windows)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/taskmgr-speed-light.webp"><img src="docs/screenshots/taskmgr-speed.webp" width="100%" alt="A página Velocidade do Gerenciador de Tarefas: os perfis Normal, Game e Work, a barra de memória com o botão Clear cache e uma lista de ajustes, cada um com sua chave"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Capturas e gravação

Aperte Win+Shift+S para recortar uma área, uma janela ou a tela inteira, ou Win+Shift+R para gravar em MP4, com o microfone se quiser. O seletor nunca aparece na gravação.

[Código →](plugins/topbar/src/snip.rs)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/capture-light.webp"><img src="docs/screenshots/capture.webp" width="100%" alt="O seletor de captura sobre a área de trabalho escurecida: uma área selecionada com o tamanho, as opções Region, Window e Full screen no topo e Copy e Done ao lado da seleção"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### WinRust Disk

Veja o que ocupa um disco num mapa de retângulos, lido direto da tabela mestre de arquivos do NTFS em segundos, e apague o que não precisa. Pastas do sistema são recusadas.

[Código →](plugins/winrust-disk)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/disk-light.webp"><img src="docs/screenshots/disk.webp" width="100%" alt="O WinRust Disk mostrando a unidade C como um treemap de pastas coloridas por tipo, com os totais e as maiores pastas numa coluna à direita"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Visualizador de fotos

Abra uma imagem em cerca de 47 milissegundos: ela é decodificada enquanto a janela ainda está sendo criada. Percorra a tira de miniaturas, veja os detalhes, defina como papel de parede.

[Código →](plugins/photoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/photos-light.webp"><img src="docs/screenshots/photos.webp" width="100%" alt="O visualizador de fotos com um papel de parede abstrato brilhante, a tira de miniaturas embaixo e o tamanho, as cores e um botão Set as wallpaper à direita"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Player de vídeo

Um player pequeno sobre os codecs do próprio Windows: prévias ao buscar, legendas, velocidade, a pasta como fila, mini player. HEVC e AV1 precisam das extensões da Store; um motor mpv opcional está nos planos.

[Código →](plugins/videoview)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/video-light.webp"><img src="docs/screenshots/video.webp" width="100%" alt="O player de vídeo em pausa: uma aurora boreal com uma legenda, a barra de progresso por capítulos e os botões embaixo, e à direita a fila com os cinco vídeos da pasta"></picture>
</td>
</tr>
<tr>
<td width="50%" valign="middle">

### Um instalador que desfaz

Ligue os programas que quiser, com uma prévia ao vivo de cada um, em um de cinco idiomas. Remove all deixa o Windows como estava, com cada valor salvo restaurado.

[Instalação →](#instalação)

</td>
<td width="50%">
<picture><source media="(prefers-color-scheme: light)" srcset="docs/screenshots/installer-light.webp"><img src="docs/screenshots/installer.webp" width="100%" alt="O instalador: uma lista de programas com chaves à esquerda, a prévia do gerenciador de arquivos à direita e os botões Remove all, Update e Install embaixo"></picture>
</td>
</tr>
</table>

**Também na caixa:**

- **Busca em milissegundos**: Alt+Space busca em todas as unidades NTFS a partir da tabela mestre de arquivos, sempre atualizada pelo diário de alterações.
- **Notificações e calendário**: uma central de notificações acima do calendário para os avisos do próprio WinRust e os balões dos ícones da bandeja, com Não perturbe.
- **Janelas à mão**: Visão de tarefas com cada janela ao vivo, Alt+Tab, listas de atalhos e prévias nos botões da barra, Win+X, Win+1..9 e histórico da área de transferência no Win+V quando o Explorer não é o shell.
- **Atalhos nossos**: Ctrl+Alt+T abre o Terminal (assim como "Abrir no Terminal" no gerenciador de arquivos), Ctrl+Alt+W organiza as janelas abertas.
- **O seu visual**: claro, escuro ou automático, cinco cores de destaque ou qualquer cor, a opacidade e o tamanho da barra, ocultar automaticamente, modelos que salvam um visual inteiro, animações completas, reduzidas ou desligadas, e cinco idiomas trocados na hora.
- **Atualizações assinadas**: uma tarefa agendada verifica as versões deste repositório, confere um manifesto assinado com ed25519 e o SHA-256 de cada arquivo, e nunca instala uma build mais antiga.
- **Um shell sem o Explorer**: o rs-shell mantém a sessão (área de trabalho, inicialização, login) e o reshell mantém Win+D, Win+E e Win+I funcionando e traz a barra de tarefas de volta se a barra cair.
- **Ferramentas de limpeza**: o rs-du limpa caches com quarentena de 30 dias; na linha de comando, o debloat desliga telemetria, Copilot, Recall e anúncios (reversível) e o purge remove os apps da Store que vêm com o Windows (irreversível, lista primeiro).
- **Em breve**: áreas de trabalho virtuais próprias.

---

## Instalação

1. Baixe o `WinRust.exe` da [última versão](https://github.com/naufalalamsyah453/winrust-refork/releases/latest) (Windows 10 ou 11, x64) ou [compile você mesmo](#compilar).
2. Execute como administrador. O SmartScreen avisa sobre um exe sem assinatura: **Mais informações → Executar assim mesmo**.
3. A janela abre com os programas recomendados ligados: a barra, a busca, o Gerenciador de Tarefas, as Configurações, o Terminal, o WinRust Disk, o visualizador de fotos e o player de vídeo, com o Explorer mantido. Ligue o rust-explorer para torná-lo o shell, desligue o que não quiser e aperte **Install**. Os componentes entram na ordem certa; um que falhe não para os outros, e a última página lista o resultado de cada um.

Se o UAC pedir a senha de outro administrador, as suas configurações ainda vão para o usuário conectado; se o instalador não souber quem é, ele para antes de mudar qualquer coisa.

**Atualizações.** Uma tarefa agendada `WinRust-update` procura uma nova versão na inicialização e uma vez por dia. Um programa em execução passa para a nova versão na próxima vez que abrir. Para desligar, desative a tarefa; para atualizar à mão, execute um `WinRust.exe` mais novo e aperte **Update**. Log: `%ProgramData%\plugin-launcher\install.log`.

**Remover.** **Remove all** no instalador, ou **Configurações → Aplicativos → Aplicativos instalados → WinRust → Desinstalar**, traz de volta a Pesquisa do Windows, a barra de tarefas, o Explorer e os serviços. Um componente: `plugin-launcher uninstall <nome>`. Ficou sem barra de tarefas ou área de trabalho? Ctrl+Alt+Del → Gerenciador de Tarefas → Executar nova tarefa → `explorer.exe`, depois rode o instalador e aperte Remove all.

### O que muda no Windows

| Componente | Mudanças |
|---|---|
| rust-search | Desliga o serviço Windows Search, bloqueia o SearchHost.exe, esconde a caixa de pesquisa da barra de tarefas |
| rtaskmgr | `taskmgr.exe` é redirecionado para ele (o arquivo do sistema fica intacto); instala o rs-du; as chaves da página Velocidade são opcionais e desfeitas na desinstalação |
| topbar | Esconde a barra de tarefas padrão; instala reshell, rs-du e um bloco opcional no perfil do PowerShell (`zoxide`, `rg`, `eza`, `bat`, inativo se faltarem) |
| rust-explorer | As pastas abrem nele; o Explorer deixa de ser o shell (e volta se a barra falhar); em instalações novas ajusta InventorySvc, DoSvc e o limite de divisão do svchost quando seus valores podem ser salvos. Requer o topbar |
| Configurações, Terminal, Disk, visualizador de fotos, player de vídeo | Só os próprios arquivos e um atalho no Iniciar, e para o visualizador e o player uma entrada em "Abrir com" |
| debloat (linha de comando) | Serviços e políticas; valores antigos salvos e restaurados na desinstalação |
| purge (linha de comando) | **Irreversível.** Remove os apps que vêm com o Windows de todos os usuários e da imagem; `purge.exe` sozinho só lista |

Os valores originais ficam em `HKLM\SOFTWARE\plugin-launcher\<componente>`; arquivos do sistema são contornados, nunca apagados.

---

## Como é feito

1. **Uma camada de desenho para todos os programas.** `ui/` (`winrust-ui`) é nossa: Direct2D e DirectWrite, DirectComposition para a barra e seus painéis, uma moldura de janela com layouts de Snap e widgets cuja lógica é testada sem janela.
2. **Imagens que dá para testar.** Toda janela se desenha num PNG sem janela (`--render`), passa por todos os estados nos dois temas (`--render-all`), confere a si mesma com o caminho real (`--selftest`) e mede seus quadros (`--bench`).
3. **Um shell sem o Explorer.** Com o rust-explorer como shell, o `rs-shell` mantém a sessão. Páginas do Windows que só abrem com o Explorer recebem o Explorer emprestado enquanto ficam abertas, com os seus direitos normais.
4. **Direitos normais para o que você abre.** A barra pode rodar elevada; o que ela abre recebe o token da própria sessão, então seus apps nunca herdam direitos de administrador.
5. **Eventos, não sondagem.** A barra segue os eventos das janelas em vez de listá-las num timer, as mudanças nas pastas chegam por notificação e nada é desenhado enquanto nada muda.
6. **Tudo pode ser desfeito.** Cada valor original é salvo antes da mudança e restaurado na desinstalação; se a barra cair, o reshell traz a barra de tarefas de volta.

```mermaid
flowchart LR
  installer["WinRust.exe<br/>instalador · atualizações · desfazer"]
  subgraph shell["O shell"]
    bar["topbar<br/>barra · Iniciar · painéis"]
    rsshell["rs-shell<br/>mantém a sessão"]
    reshell["reshell<br/>atalhos · vigia"]
    explorer["rust-explorer<br/>arquivos · área de trabalho"]
  end
  subgraph apps["Apps"]
    term["rs-term<br/>Terminal"]
    settings["rust-settings"]
    taskmgr["rtaskmgr"]
    search["rust-search"]
    disk["WinRust Disk"]
    photos["Visualizador de fotos"]
    video["Player de vídeo"]
  end
  ui[("winrust-ui<br/>Direct2D · DirectComposition · widgets")]
  installer -- "instala, salva os originais" --> shell
  installer --> apps
  reshell -- "traz a barra de tarefas de volta" --> bar
  rsshell -- "mantém a área de trabalho, empresta o Explorer" --> explorer
  shell --> ui
  apps --> ui
```

## Números

Uma máquina (Windows 11, notebook Ryzen, SSD NTFS); ordens de grandeza, não resultados de laboratório.

| O quê | Windows | WinRust Refork | |
|---|---|---|---|
| Achar um arquivo em todo o C: (rust-search vs `dir /s` em uma pasta) | 8.340 ms | 45 ms | **185× mais rápido** |
| Copiar 5.000 arquivos pequenos, ~160 MB (copiador próprio vs IFileOperation) | 16,3 s | 2,3 s | **7× mais rápido** |
| Compactar os mesmos arquivos em ZIP (vs `Compress-Archive`) | 48,4 s | 0,75 s | **64× mais rápido** |
| Copiar um arquivo de 1 GB | 0,58 s | 0,60 s | igual |
| Exe do gerenciador de arquivos | 3.280 KB (explorer.exe) | 1.870 KB | 43% menor |
| Exe do Gerenciador de Tarefas | 5.791 KB (Taskmgr.exe) | 1.718 KB | 70% menor |

A busca lê um índice MFT pronto (cerca de 50 MB de memória), enquanto o `dir` percorre o disco. Os números de cópia e ZIP vêm de `cargo test -p rust-explorer --release bench -- --ignored`.

---

## Para desenvolvedores

```
src/          o instalador (plugin-launcher.exe, publicado como WinRust.exe): tabela PLUGINS, install/, update/, ui/
common/       winrust-common: idiomas (t!/tf!), estilos e paletas, registro, processos, leitor de MFT
ui/           winrust-ui: host de janela, renderizador Direct2D/DirectComposition, widgets, --render/--selftest/--bench
plugins/      um crate por programa: topbar, rust-explorer, rs-shell, rust-settings, rtaskmgr-win32, winrust-disk, photoview,
              videoview, rust-term, rust-search (workspace próprio), rs-du, debloat, purge
ReShell/      reshell: atalhos da área de trabalho e o vigia da barra
scripts/      build, atualizar um plugin, release, as imagens do README
```

### Compilar

Windows x64, Rust 1.100+ com o toolchain MSVC.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-all.ps1   # plugins -> payload\ -> target\release\plugin-launcher.exe
cargo test --workspace --release                                   # e: cd plugins\rust-search; cargo test --release
```

`build-plugins.ps1` compila só os plugins, `update-plugin.ps1 <plugin>` recompila e reinstala um, `user-mode.ps1` roda as partes do shell sobre o Explorer sem administrador, `readme-shots.py` desenha as imagens desta página.

### Ver uma janela sem executá-la

```powershell
target\release\topbar.exe --render-panel out.png start state=picker scale=1.5
target\release\rs-term.exe --render out.png state=blocks light
target\release\rtaskmgr-win32.exe --render-all shots\        # todos os estados, escuro e claro, 1x e 1.5x
```

### Linha de comando (administrador)

```
plugin-launcher list
plugin-launcher install <plugin>... --yes     (ou `all`; sem --yes só mostra os avisos)
plugin-launcher uninstall <plugin>
plugin-launcher rollback --yes                (remover tudo)
plugin-launcher autoupdate                    (uma verificação de atualização agora)
```

Para adicionar um plugin: um crate em `plugins/`, uma linha em `payload.txt`, um par install/uninstall em `src/install/` que salve os originais primeiro e uma entrada em `PLUGINS`.

---

## Créditos

O WinRust Refork é um fork do [WinRust, de Lemxy](https://github.com/Lemxy/WinRust). A base do instalador, o rust-search, o copiador de arquivos e boa parte do trabalho de sistema vêm desse projeto e dos seus [colaboradores](CONTRIBUTORS.md). Bugs e ideias para o WinRust Refork vão para as [nossas issues](https://github.com/naufalalamsyah453/winrust-refork/issues).

## Licença

[MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE), à sua escolha.
