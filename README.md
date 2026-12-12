# Mark II · PC Monitor

Painel escuro, em tempo real, do que acontece dentro do seu PC: a CPU com cada núcleo, a placa de vídeo com VRM, memória e ventoinhas, as temperaturas, os discos, a rede e os alertas. Tudo desenhado direto na GPU, sem navegador embutido, em Rust. Roda no **Windows**, no **Linux** e no **Mac**, e o celular, o iPhone e os óculos de VR leem o PC pela rede local.

![Mark II no Mac](docs/img/mac.png)

<!-- Captura do Windows: salve como docs/img/windows.png e acrescente aqui:
![Mark II no Windows](docs/img/windows.png)
-->

## Onde roda

| Sistema | App | Como instalar |
|---|---|---|
| **Windows 10/11 (x64)** | GPUI nativo, com sensores completos (CPU, ventoinhas, placa-mãe) e RGB | zip em [Releases](https://github.com/AkaiNeko228/MarkII/releases/latest) |
| **Linux (x64)** | GPUI nativo, sensores direto do kernel, sem administrador | `.tar.gz` em [Releases](https://github.com/AkaiNeko228/MarkII/releases/latest) |
| **Mac (Intel, macOS 13+)** | GPUI nativo, temperaturas e ventoinhas pelo SMC | `.zip` em [Releases](https://github.com/AkaiNeko228/MarkII/releases/latest) |
| **Android, Quest, Pico** | app que lê o PC pela rede local | APK em [Releases](https://github.com/AkaiNeko228/MarkII/releases/latest), por sideload |
| **iPhone** | app SwiftUI que lê o PC pela rede local | só o código, em `ios/`: compile no Xcode (veja abaixo) |

### Mac

O app não é assinado. Na primeira vez, clique com o botão direito em **Mark II** e escolha **Abrir**. No Mac não há painel do SteamVR nem controle de RGB, e a atualização mostra "Ver no GitHub" em vez de instalar sozinha.

### iPhone

<img src="docs/img/iphone.png" alt="Mark II no iPhone, aba Painel" width="280">

Não há IPA para baixar, porque isso exige uma conta paga da Apple. Com um Apple ID gratuito dá para instalar pelo Xcode: abra `ios/MarkII.xcodeproj`, escolha o seu Apple ID em **Signing → Team**, ligue o Modo de Desenvolvedor no iPhone e rode. O app expira em 7 dias; rodar de novo pelo Xcode renova.

### Celular, óculos e iPhone

No PC, abra Configurações do Mark II e ligue **Permitir o app Mark II na rede local**. Ele mostra o endereço e um PIN de 6 dígitos; digite os dois no app. O servidor é **só leitura**, vem desligado por padrão e roda apenas enquanto o Mark II está aberto.

## Privacidade e segurança

- Nada fica rodando em segundo plano: fechar a janela encerra o Mark II e tudo que ele iniciou.
- Os logs nunca guardam o PIN nem os tokens.
- O app não envia dados para a internet; só consulta o GitHub para saber se há versão nova.

## O que mostra

Tudo é lido do PC de quem está usando: nada é fixo para um modelo de CPU, GPU ou placa.

| Bloco | Dados | Fonte |
|---|---|---|
| Marcas | logo da marca da CPU (Intel/AMD + geração), GPU (NVIDIA, AMD Radeon, Intel Arc), placa-mãe e de cada pente de RAM | nome do hardware + código JEDEC |
| CPU | carga por núcleo, por thread **ou os dois juntos** (botão no painel), clock min/máx atual e da sessão | Windows |
| CPU | temperatura do pacote e por núcleo, Core max, potência (pacote e núcleos), Vcore da placa, VID pedido pela CPU e por núcleo, barramento | sensores (LHM) |
| GPU | uso, temperatura, hotspot, memória, VRM, tensão, consumo e limite, VRAM, clocks, fan (% e rpm) | NVML + sensores |
| Memória | uso, frequência, tipo, tensão, latência (CL-tRCD-tRP-tRAS em ciclos e ns), temperatura do pente, consumo do controlador, canais | WMI + SPD |
| Placa-mãe | slots de RAM usados, conectores de fan usados, VRM, chipset, tensões, controladores RGB USB | SMBIOS + chip de sensores |
| Ventoinhas | quantas existem e quais giram, rpm e % de cada conector | chip de sensores |
| Discos | espaço, temperatura, vida útil, horas ligado | Windows + SMART |
| Rede, processos | download/upload, top 6 por CPU | Windows |

Quando o sensor não existe no hardware (por exemplo, temperatura da memória numa GPU que não tem esse sensor, ou VRM numa placa sem termistor), o painel mostra "—" com o motivo.

### Sensores completos (LibreHardwareMonitor + PawnIO)

CPU, ventoinhas e placa-mãe só podem ser lidos com acesso de kernel. O app usa a [LibreHardwareMonitorLib](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) (MPL-2.0) num processo auxiliar, `markii-sensors.exe`, com o driver assinado [PawnIO](https://pawnio.eu/):

- Ao abrir, o app pede permissão de administrador (UAC) **só para o auxiliar**; a interface continua como usuário comum.
- O auxiliar **só envia** dados por um *named pipe* local; ele não recebe comandos.
- Se o UAC for recusado, aparece um aviso e o auxiliar roda **sem administrador** (GPU e discos continuam funcionando) com um botão "Tentar com administrador".
- Se o PawnIO não estiver instalado, o aviso tem o botão "Instalar PawnIO", que roda o instalador oficial que vem junto do app (`vendor/pawnio/`, GPL-2.0). Nada é baixado da internet.
- O HWiNFO continua funcionando como fonte alternativa, se estiver aberto com *Shared Memory Support*.

## Rodar

Requisitos: Rust (MSVC). O app principal agora é **nativo em GPUI** (o framework de interface do editor Zed, desenhado direto na GPU, sem navegador embutido).

```bash
cargo run -p markii-gpui            # app GPUI (principal)
cargo build -p markii-gpui --release
```

No build *release* o GPUI compila shaders com o `fxc.exe` do Windows SDK. O caminho está em `.cargo/config.toml` (`GPUI_FXC_PATH`); ajuste se o seu SDK estiver em outro lugar.

O auxiliar de sensores é .NET (precisa do SDK .NET 10 só para compilar):

```bash
dotnet publish sensors -c Release -o target/sensors
```

O app procura `markii-sensors.exe` ao lado do executável, em `sensors/` ou em `../sensors/` (o `target/sensors` acima serve para `target/release`). A variável `MARKII_SENSORS` aponta para outro caminho.

Para gerar os zips de release (compila tudo e confere se cada zip tem o auxiliar, o instalador do PawnIO e as licenças):

```bash
powershell -ExecutionPolicy Bypass -File scripts/package.ps1
```

A versão com interface web (Tauri) continua no repositório e tem os mesmos painéis:

```bash
npm install
npm run dev
```

## Estrutura

```
crates/markii-core/   coleta de dados, sem interface
  lib.rs              Collector: sysinfo + NVML + sensores + clocks reais + alertas
  lhm.rs              inicia o auxiliar (UAC), lê o pipe e mapeia os sensores do LHM
  ram.rs              latência em ciclos, mapa de slots, canais
  brands.rs           reconhece a marca de CPU, GPU, placa-mãe e RAM; logos (Simple Icons, CC0)
  hwinfo.rs           memória compartilhada do HWiNFO (fonte alternativa)
  hw.rs               estruturas dos sensores + mapeamento do HWiNFO
  cpufreq.rs          clock real por núcleo (contadores PDH do Windows)
  pcinfo.rs           identificação do PC (WMI) e detecção do cooler
  linux.rs            sensores no Linux (hwmon, /proc/stat, RAPL)
  pcinfo_linux.rs     identificação do PC no Linux (/sys, lspci, dmidecode)
  mac.rs              sensores no Mac (SMC pelo IOKit, carga da GPU pelo IOAccelerator)
  pcinfo_mac.rs       identificação do PC no Mac (sysctl, system_profiler)
  alerts.rs           configuração e motor de alertas
  rgb.rs              controle de RGB: cliente do SDK do OpenRGB, processo e reaplicar no login
  snapshot.rs         resumo dos números para o overlay de VR e o app Android
  remote.rs           servidor na rede local para o app Android (PIN + token; só leitura, mais os botões do deck se ligados)
  deck.rs             stream deck: deck.json, teclas de mídia/atalhos, abrir programas, bloquear
crates/markii-gpui/   app nativo GPUI
  view.rs             layout, cabeçalho, Este PC, refrigeração, temperaturas, configurações
  panels.rs           CPU (núcleos/threads), GPU, memória, placa-mãe, ventoinhas, aviso de sensores
  draw.rs             gráficos e sprites desenhados (barras, linhas, ventoinhas, coolers)
  theme.rs            temas (grafite, roxo, carmesim, azul profundo, pastel) e troca de cores
  rgb_view.rs         janela de controle de RGB
  vr.rs               painel no SteamVR (processo --vr-overlay, OpenVR)
  main.rs             janela, bandeja, notificações, thread de coleta
sensors/              auxiliar .NET com LibreHardwareMonitorLib (roda com admin)
src-tauri/ + ui/      versão Tauri (interface web), usa o mesmo markii-core
android/              app Android (Quest, Pico, celular, tablet 4.4+) que lê o Mark II pela rede local e faz de stream deck
ios/                  app iPhone (SwiftUI) que lê o Mark II pela rede local
```

As duas versões leem o mesmo `%APPDATA%\com.akaineko.markii\config.json`.

## Sprint 2

- **Identidade visual própria**: grafite + âmbar, fonte Bahnschrift, gráficos em barras.
- **Este PC**: fabricante/modelo, placa-mãe, BIOS, Windows, CPU, cada pente de RAM, GPU e driver, modelo de cada disco, com dicas (ex.: RAM em single channel).
- **Refrigeração**: detecta water cooler ou air cooler (bomba nos sensores do HWiNFO ou controlador USB de AIO conhecido) e mostra o desenho correspondente com ventoinhas/bomba animadas. Dá para escolher manualmente nas configurações.
- **Alertas**: CPU, GPU, RAM e discos acima do limite por X segundos → faixa vermelha no app + notificação do Windows, com intervalo para não repetir.
- **Bandeja**: o ícone mostra CPU/GPU/RAM no tooltip; clique traz a janela para frente; menu com "Sair". Fechar a janela encerra o app (desde a v0.6.1).
- Configurações salvas em `%APPDATA%\com.akaineko.markii\config.json`.

## Sprint 4

- Sensores próprios (LibreHardwareMonitor + PawnIO), sem depender do HWiNFO.
- CPU: alternar entre núcleos e threads; potência, Vcore, VID, Core max, clock mín./máx.
- GPU compacta com hotspot, memória, VRM, tensão, consumo e clock da memória.
- Painéis novos de Memória RAM e Placa-mãe; ventoinhas com contagem.

## v0.5

- Logo da marca nos painéis: CPU (Intel/AMD, com a geração ou série), GPU (NVIDIA, AMD Radeon, Intel Arc), placa-mãe (ASUS, ROG, MSI, Gigabyte...) e cada pente de RAM (Kingston, Corsair, G.Skill, HP...). Marcas sem logo livre aparecem como um selo de texto.
- CPU: terceira opção "Ambos" mostra cada núcleo com a carga das suas threads.
- Logos: [Simple Icons](https://simpleicons.org) (CC0). As marcas pertencem aos seus donos e só identificam o hardware.

## v0.5.1

- Temas: **Grafite** (padrão), **Roxo** (preto com roxo escuro), **Lavanda**, **Menta** e **Pistache** (pastel escuros), **Vice City** (neon rosa e ciano). Escolha em Configurações → Tema; muda na hora e fica salvo.

## v0.5.2

- **Linux (x64)**: versão nativa GPUI. Sensores direto do kernel (hwmon/lm-sensors), sem driver extra nem administrador; GPU NVIDIA pelo NVML e AMD pelo amdgpu. Potência da CPU (RAPL) e marca/slot de cada pente (dmidecode) só como root. Sem ícone na bandeja. O build é feito pelo GitHub Actions (`.github/workflows/linux.yml`), que anexa o `.tar.gz` ao release.
- Correção: no GPUI os logos SVG saíam com vermelho e azul trocados (o logo da Intel aparecia laranja).

## v0.6.0

- **Controle de RGB** (versão GPUI, Windows e Linux): botão **RGB** no topo abre a janela com memória RAM, placa de vídeo, placa-mãe, cooler (water ou air) e ventoinhas/fitas. Escolha cor, brilho e efeito por dispositivo e clique em Aplicar.
  - Usa o [OpenRGB](https://codeberg.org/OpenRGB/OpenRGB) 1.1 (GPL-2.0), que vem junto no zip (`openrgb/`) e no tar.gz (`OpenRGB.AppImage`); nada é baixado ao rodar. O Mark II roda o OpenRGB escondido como servidor local (127.0.0.1:6742) e conversa pelo SDK.
  - **Cores mantidas sem abrir o app**: grava na memória do dispositivo quando ele suporta e salva o perfil "MarkII"; "Reaplicar ao ligar o PC" cria a tarefa **Mark II RGB** no Agendador do Windows (com administrador, para RAM/GPU via SMBus) ou `~/.config/autostart/markii-rgb.desktop` no Linux.
  - Windows: RAM, GPU e placa-mãe precisam do driver PawnIO e de administrador. Linux: regras udev do OpenRGB e `i2c-dev` (veja o LEIA-ME).
- Temas novos (só GPUI): **Carmesim** (preto com vermelho carmesim) e **Azul profundo**.

## v0.6.1

- **Nada fica rodando em segundo plano**: fechar a janela encerra o Mark II, o auxiliar de sensores e o OpenRGB (o ícone da bandeja só mostra os números e reabre a janela; não minimiza mais para a bandeja).
- O OpenRGB só roda enquanto a janela de RGB está aberta; ao fechá-la ele é encerrado e as cores continuam no hardware.
- O OpenRGB roda dentro de um *job* do Windows ligado ao Mark II (`markii-sensors.exe --openrgb`): se o Mark II for fechado à força ou travar, o Windows encerra o OpenRGB junto. No Linux, o kernel faz o mesmo (`PR_SET_PDEATHSIG`).
- A tarefa de login "Mark II RGB" só aplica o perfil e fecha o OpenRGB em seguida.

## v0.6.2

- **Cores voltam ao reiniciar o PC.** O OpenRGB 1.1 recusa "salvar perfil" vindo do SDK, então a v0.6.0/0.6.1 não tinha o que reaplicar. Agora o Mark II guarda cor, efeito e brilho de cada dispositivo em `rgb.json` (pasta de configurações) ao clicar em Aplicar, e a tarefa de login roda `MarkII.exe --apply-rgb`: sem janela, liga o OpenRGB, espera os dispositivos, reaplica, fecha o OpenRGB e sai. Cada execução fica anotada em `rgb-login.log`.
- Botão **Excluir tarefa "Mark II RGB"** na janela de RGB.
- A janela se ajusta à tela (no máximo 90% da largura e 80% da altura) e abre centralizada.

## v0.7.0

- **Painel no SteamVR**: botão **VR** no topo (ou Configurações → Realidade virtual) mostra CPU, GPU, RAM, ventoinhas e alertas no pulso direito dentro do SteamVR (Quest via Link/Air Link/Virtual Desktop, Index, Vive...). Desligado por padrão.
  - Roda num processo separado (`markii --vr-overlay`) que recebe os números do Mark II pelo stdin: não abre o SteamVR sozinho, se solta quando o SteamVR fecha e termina quando o Mark II termina. Desligado, não roda nada.
  - Usa o `openvr_api` oficial da Valve (OpenVR 2.15.6, BSD-3) pela API C; o painel é desenhado em software (tiny-skia + ab_glyph).
- **App Android** (`android/`, Kotlin, sem bibliotecas extras): janela 2D para Quest 3/3S, Quest 2/Pro, Pico 4 e celulares. Instalação por sideload (adb, SideQuest ou modo desenvolvedor do Pico). O APK é gerado pelo GitHub Actions (`.github/workflows/android.yml`).
- **Acesso pela rede local** para o app (Configurações → Celular e óculos), desligado por padrão: só com a janela do Mark II aberta, só rede local, pareamento com PIN de 6 dígitos (troca a cada pareamento; 5 erros trocam o PIN e pausam 30 s), token por aparelho e só leitura (`/v1/hello`, `/v1/pair`, `/v1/snapshot`). "Desconectar todos" remove os aparelhos pareados.
  - **Liberar no firewall**: se o Windows estiver bloqueando, o botão troca as regras do `markii.exe` por uma só (TCP, porta do Mark II, só a sub-rede local), com um UAC.
- **Óculos / celular no PC**: o app manda o status do próprio aparelho junto com cada leitura (bateria e se está carregando, temperatura da bateria, aquecimento do sistema, memória, armazenamento livre, sinal do Wi-Fi, tempo ligado) e o Mark II mostra num painel "Óculos / celular". Só números de status; dá para desligar no app.
- **Temas no app Android**: Material You (cores do papel de parede, Android 12+) e os 8 temas do Mark II, no botão **Tema**.
- O APK é assinado sempre com a mesma chave (segredo do GitHub), então as atualizações instalam por cima.

## v0.7.1

- **Criar log** (Configurações → Log): o Mark II guarda os eventos da sessão só na memória (sensores, RGB, painel VR, rede local, pareamento, firewall) e, quando você clica, salva `markii-log-<data>.txt` na pasta de configuração e abre a pasta. Nada é gravado sozinho; o arquivo não inclui PIN nem chaves de pareamento.
- Janela cabe na tela também com escala de 125%/150% (notebooks): o tamanho vem da área útil do Windows, sem a barra de tarefas.
- GPU integrada (Intel HD/UHD/Iris, APUs AMD): sem "chips de VRAM" inventados; mostra a temperatura do chip do processador, consumo, clock e "memória compartilhada".

## v0.7.2

- **App Android com 4 abas**: **Painel** (anéis de CPU/GPU/RAM no celular em pé; três colunas grandes na janela deitada do Quest/Pico), **Detalhes** (carga de cada thread, GPU, RAM, discos, ventoinhas, rede), **Este aparelho** (bateria, aquecimento, memória, armazenamento e Wi-Fi do próprio celular/óculos) e **Ajustes** (conexão, tema, enviar status ao PC, desconectar).
- O Mark II do PC passa a enviar a carga de cada thread e o uso dos discos para o app (apps antigos continuam funcionando).

## v0.7.3

- **Baterias do SteamVR**: com o modo VR ligado, o Mark II lê a bateria do óculos, dos controles e dos rastreadores pelo SteamVR (a cada 10 s) e mostra num cartão "SteamVR" no PC, no topo do painel do pulso (`Óculos 62%  E 80%  D 75%`, `+` = carregando) e na aba Detalhes do app Android.
- Correções de detecção:
  - Dispositivos de áudio, rede e periféricos não são mais vistos como water cooler (o VoiceMeeter "VAIO" contava como "AIO"; teclados/headsets Corsair e placas Aquantia também). Agora só nomes de produtos de refrigeração líquida contam.
  - O conector CPU_OPT só conta como bomba em rotação de bomba (≥ 2200 rpm); em rotação de ventoinha é um segundo fan do air cooler.
  - Processadores AMD antigos (FX "Eight-Core", Athlon "Dual-Core", Phenom) não aparecem mais como Intel.
  - Adaptadores de vídeo virtuais (Virtual Desktop, Parsec, área de trabalho remota...) não são mais escolhidos como a GPU monitorada.
  - O indicador NVML só fica verde com uma placa NVIDIA.
  - Placas com chipset Intel H310/H410/H510/H610 mostram 2 slots de RAM (a BIOS de muitas informa 4).
- Painel da CPU sem espaço vazio em processadores com poucos núcleos.

## v0.7.4

- **Water cooler em placas que não dão nome aos conectores** ("Fan #1", "Fan #2"...): um conector que fica a 1750+ rpm por 20 s com a CPU fria (até 55 °C) e nunca cai abaixo de 1500 rpm conta como bomba (palpite). Ventoinhas de air cooler que só aceleram com a CPU quente não contam.
- Novo desenho do air cooler: torre vista de frente, ventoinha presa nas aletas, heatpipes e base sobre a CPU.
- Mais controladores reconhecidos: Cooler Master MasterLiquid, ASUS ROG Ryujin/Ryuo/Strix LC, TUF Gaming LC, AORUS Waterforce, Corsair iCUE LINK e H100x/H150x, Phanteks Glacier.
- O log do painel VR mostra, para cada óculos/controle do SteamVR, o driver, o modelo e o que ele informa sobre a bateria (para entender controles sem bateria, como os do Pico).
- O log passa a incluir a placa-mãe, a refrigeração detectada (e o motivo), cada ventoinha com rpm e os controladores de refrigeração encontrados.

## v0.8.0 (beta)

- **Painel do SteamVR com 4 modos**: Relógio (hora no centro, CPU e GPU em anéis), Gráfico (temperaturas dos últimos 5 minutos com a linha do limite), Baterias (óculos e controles em destaque, com estimativa de tempo restante do óculos) e HUD (só uma pílula, o resto transparente). Troca apontando o controle esquerdo para os botões embaixo do painel (aparece um ponto branco) e apertando o gatilho, ou em Configurações → Realidade virtual. O painel segue o tema do Mark II e tem o logo no topo.
- **Sons**: alerta, alerta resolvido, confirmação e abertura do app, feitos para o Mark II. Cada um pode ser trocado por um .wav seu (Configurações → Alertas).
- **RGB**: cor manual com R/G/B e matiz (clique ou arraste), ver nos LEDs ao vivo, cor do tema, cor aleatória, apagar LEDs, cores favoritas e degradê de 2 cores.
- **Animações**: barras que deslizam até o valor novo, painéis entrando em sequência na abertura, alerta pulsando, telas de configuração e RGB aparecendo suavemente e rolagem suave.
- **Temas**: Pistache agora é escuro; novo tema Vice City (neon); Algodão-doce removido.
- **Menos CPU**: lista de processos atualizada no máximo 1 vez por segundo e animações mais lentas quando o Mark II está atrás de outra janela (um jogo). Aviso quando o intervalo de 0.5s está ligado.
- O Mark II agora mostra **BETA** no cabeçalho.


## v0.8.1 (beta)

- **Painel do SteamVR não prende mais os controles**: o jogo continua respondendo com o painel na tela.
- **Controle esquerdo**: um ponto branco mostra para onde ele aponta no painel e o botão embaixo acende; o gatilho troca de modo.
- **Posição e tamanho livres**: segure o grip esquerdo com o ponto no painel e arraste para onde quiser (fica preso ao controle direito); com ele seguro, o analógico esquerdo aumenta ou diminui. Fica salvo; "Voltar o painel para o pulso" em Configurações desfaz.
- O painel não pisca mais quando os números mudam.
- **Atualizador**: ao abrir, o Mark II confere a última versão no GitHub e mostra um aviso com "Atualizar". Baixa o zip, confere o SHA-256, troca os arquivos e reabre. Quem está na v0.8.0 precisa baixar esta à mão; as próximas chegam pelo botão.

## v0.8.2 (beta)

- **Water coolers Thermalright**: Frozen Notte, Magic, Prism, Warframe, Edge, Horizon, Vision e Infinity, Aqua Elite, Grand Vision e Core Vision são reconhecidos, inclusive a tela LCD USB dos modelos com tela.
- **Bomba no conector CPU_FAN** (como a Thermalright manda ligar): um CPU_FAN que fica a 2600+ rpm com a CPU fria conta como bomba, e as ventoinhas do radiador não são confundidas com ela.
- **RGB**: a tela de RGB explica que water coolers e ventoinhas ARGB ligados na placa-mãe aparecem na zona ARGB da placa-mãe.
- Corrigido o build para Linux da v0.8.1.

## v0.8.3 (beta)

- **Rotação da bomba e das fans do radiador** com o tipo "Water cooler" escolhido à mão: quando nenhum conector se chama PUMP, o conector mais rápido (1500+ rpm) é a bomba e o seguinte são as fans do radiador. O painel diz qual conector foi escolhido.
- **Bomba no CPU_FAN** também é reconhecida com a CPU até 70 °C parada (antes, só até 55 °C).
- Quando nenhuma ventoinha é lida, o painel de refrigeração explica que faltam os sensores completos (driver PawnIO e administrador).

## v0.8.4 (pre-release)

- **RGB de water coolers e fans ARGB na placa-mãe**: o conector ARGB começa com 0 LEDs no OpenRGB, e por isso a cor não chegava. Agora ele recebe 60 LEDs na primeira vez e, na tela de RGB, cada conector ARGB tem "LEDs ligados" para ajustar. Fica salvo.
- **Painel do SteamVR não congela mais com o tempo**: a fila de eventos do SteamVR é esvaziada a cada volta, e o log registra a cada 10 minutos que o painel continua funcionando.
## v0.9.0 (beta)

### Mac (Intel) e iPhone
- **Mac**: versão nativa para macOS 13 ou mais novo, no zip `MarkII-v0.9.0-macos-x64.zip`. Temperaturas da CPU, dos núcleos, da GPU e da placa e as ventoinhas vêm do SMC; a carga da GPU vem do `IOAccelerator`; modelo, RAM e discos vêm do `system_profiler`. Não precisa de driver nem de administrador.
  - O app não é assinado: na primeira vez, clique com o botão direito em **Mark II** e escolha **Abrir**.
  - No Mac não há painel do SteamVR nem controle de RGB, e a atualização mostra "Ver no GitHub" em vez de instalar sozinha.
  - Correção: as notificações de alerta não pedem mais um app chamado "use_default".
- **iPhone**: app em SwiftUI (pasta `ios/`) que lê o Mark II do PC pela rede local, igual ao Android. Sem conta paga da Apple ele é instalado pelo Xcode e precisa ser reinstalado a cada 7 dias.

### Benchmark e teste de stress
- **Benchmark** (botão ⏱ no PC e aba ⏱ no Android): CPU com 1 núcleo e com todos (os pontos do PC e do celular são comparáveis), cópia da memória e velocidade do disco, com a temperatura mais alta e o clock durante o teste e um histórico dos resultados.
- **Teste de stress (experimental)**: escolha CPU, GPU, memória e/ou disco, um de cada vez ou todos juntos, de 1 a 30 minutos. Todas as leituras dos sensores (consumo, tensões, temperaturas, clocks, ventoinhas; no Android, bateria e sensores térmicos) vão para um CSV, com um resumo de mínimo, média e máximo por fase. O teste de memória conta erros. Para sozinho com temperatura alta e quando a tela ou o Mark II fecha.

### Tablet e celular como stream deck
- **Aba Deck no app Android**: botões grandes com ícones, vibração e um flash que mostra se o PC executou, e uma faixa com CPU, GPU, RAM, rede e hora. Os botões ficam no PC (`deck.json`, Configurações → **Editar botões**) e também podem ser editados pelo app, se você permitir. Ações: teclas de mídia, atalhos (inclusive teclado numérico), abrir programa/pasta/link, digitar texto, bloquear o Windows e reaplicar o RGB. O app só manda o id do botão.
- **Monitor extra**: o tablet vira uma segunda tela do PC (com o Virtual Display Driver) e o toque vira mouse. O monitor virtual só existe enquanto a aba Monitor está aberta.
- **Widget** de tela inicial e de tela de bloqueio com CPU, GPU, RAM e rede, e a opção de abrir o app por cima da tela de bloqueio.
- **App Android a partir do 4.4**, para tablets e celulares antigos; bloqueio da câmera e opção de abrir como tela inicial.
- Tudo desligado por padrão: precisa da rede local e da opção de cada recurso ligadas, com o mesmo pareamento por PIN.

### Windows
- **Instalador** `MarkII-Setup-v0.9.0.exe`: instala para o seu usuário, cria atalhos e aparece em "Aplicativos instalados" (o zip continua disponível).
- A barra do topo não sai mais da janela: os botões descem para uma segunda linha quando falta espaço.
- "Sair" na bandeja agora encerra tudo, igual a fechar a janela.

## v0.9.1 (beta)

### Memória RAM
- **Latência (CL) e tRFC**: nos Ryzen, os valores em uso são lidos do controlador de memória. Nos outros PCs, vêm do perfil XMP/EXPO que está ativo ou do padrão JEDEC do pente. O painel mostra de onde veio cada valor.
- **DDR5**: o CL agora é sempre par, como na especificação (antes aparecia 39 em vez de 40).
- Com overclock manual que não dá para ler, o painel mostra "—" em vez de um número errado.
- **Tensão**: o app não confunde mais a tensão dos pentes com outras da placa-mãe (terminação, controlador de memória). Em DDR5 com XMP/EXPO, mostra a tensão do perfil.

### Placas de vídeo
- **Dedicada e integrada separadas**: em PCs com as duas, o painel tem um botão para ver a dedicada, a integrada ou as duas.
- Os sensores da GPU integrada não se misturam mais com os da placa NVIDIA.

### Mac
- As duas GPUs, com o mesmo botão, e a tensão da memória. O macOS não informa o CL: o app mostra o valor padrão da frequência.

## v0.9.2 (beta)

- **Sem sons**: o Mark II não toca mais nenhum som (abertura, alerta, alerta resolvido e confirmação). Os alertas continuam no painel e nas notificações.

## v0.9.3 (beta)

- **Timings da RAM em uso nos Intel**: CL, tRCD, tRP e tRAS agora são lidos do controlador de memória, como já era nos Ryzen, e funcionam mesmo com overclock manual. Na 6ª a 10ª geração, o tRFC também.
- Isso usa o módulo oficial `IntelMCHBAR` do PawnIO (LGPL-2.1), que só lê.
- Testado num i7-9700. Nas outras gerações, se o valor lido não fizer sentido, o painel volta para o perfil XMP ou o padrão do pente.

## v1.0.0

- **FPS no jogo (overlay, Windows)**: FPS, 1% low, tempo de quadro, GPU, VRAM, CPU e RAM por cima do jogo. Ligue em Configurações → FPS no jogo e escolha o canto, o tamanho e o que mostrar. **Ctrl+Shift+F10** esconde e mostra.
  - O Mark II não entra no processo do jogo: o FPS vem do próprio Windows, e o overlay é uma janela transparente por cima. Precisa dos sensores com administrador.
  - Use o jogo em janela sem borda. Em tela cheia exclusiva o overlay pode não aparecer.
- **Tensão da RAM DDR5**: o painel mostra a tensão ajustada em cada pente, lida do próprio pente, e não mais a do perfil XMP/EXPO.
- **GPU integrada AMD**: a temperatura do SoC não aparece mais como se fosse a da GPU. Quando só ela existe, o painel avisa.
- **Log**: inclui os sensores da GPU e da memória com os nomes, para comparar com outros programas.

## Próximos sprints

- Sprint 3: histórico gravado em disco e gráficos de longo prazo
- Sprint 4: modo compacto sempre no topo
