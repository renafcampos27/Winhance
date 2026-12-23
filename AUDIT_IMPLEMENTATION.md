# Winhance 26.06.12 - melhorias das auditorias

Data: 19-10-2026. Alteracoes locais sobre o arquivo fornecido pelo utilizador.
Baseline recuperavel: commit `a9400ca` no repositorio Git local criado nesta pasta.
Os tres relatorios foram usados como analise tecnica e propostas; os exemplos de comandos nao foram executados no Windows.

## Implementado

### Energia
- WIN-PWR-001: descoberta sem apagar/ativar planos; planos com o GUID Winhance e nome personalizado sao preservados tambem na selecao.
- WIN-PWR-002: interface nativa injetavel, leitura/escrita por GUID explicito, verificacao dos retornos, verificacao dos valores antes/depois de ativar e falhas propagadas ate ao executor de definicoes.
- WIN-PWR-003: selecionar um plano existente nao reaplica recomendacoes; selecionar novamente o plano ativo nao provoca ativacao.
- WIN-PWR-004: payloads AC/DC incompletos sao recusados antes da escrita. Conversoes invalidas e overflow nao passam silenciosamente a zero.
- WIN-PWR-005: validar existencia nao escreve no Registo nem faz esperas/reenumeracoes para mostrar opcoes ocultas.
- Escritas PowerCfg serializadas dentro do processo; estado anterior lido antes da primeira escrita, com tentativa de compensacao em caso de falha. Falhas de compensacao ficam no log; isto nao substitui um backup .pow persistente.
- WIN-UI-001: eventos numericos exigem foco no controlo, valor finito e ausencia de aplicacao/atualizacao programatica. Nao e ainda o modelo completo de edicao com commit/debounce.
- Corrigido o indicador de recomendacao quando so existem valores DC.

### Windows Update
- WIN3-SEC-301/302: retirados os percursos que mudavam ACLs, renomeavam DLLs ou apagavam as suas copias. O antigo modo Disable e recusado antes de qualquer alteracao.
- Backups *_BAK.dll de instalacoes antigas bloqueiam mudancas de politica e pedem reparacao controlada. Nao se faz reparacao automatica de DLLs/ACLs.
- WIN3-WU-305/321: comandos e escritas do Registo que falham propagam erro. Nao existe ainda resultado tipado por servico nem verificacao SCM completa.
- WIN3-WU-318: descoberta de legado usa a pasta do sistema obtida do Windows.
- Pausar atualizacoes deixou de aplicar implicitamente outras recomendacoes.

### Desinstalacao
- WIN-UN-201/202: WinGet usa ID exato; apenas o codigo explicito de ausencia prova ausencia. Timeout, excecao ou falha da consulta nao sao sucesso.
- WIN-UN-203: codigo de saida do desinstalador do Registo e verificado; reinicio necessario nao e apresentado como remocao verificada. E consultado novamente o Registo.
- WIN-UN-204/206: fallback por nome exige igualdade; removida a heuristica que acrescentava flags Inno a qualquer nome contendo setup/unins. A resolucao completa por ProductCode/editor e ambiguidades continua pendente.
- WIN-UN-205: deteccao por caminho nao autoriza apagar recursivamente; esse percurso e recusado com explicacao.
- WIN-UN-207/208: falhas em lotes impedem sucesso global; operacoes adiadas nao sao registadas como Removed.
- WIN-UN-209/210/211: excecoes de scripts sao falhas; scripts gerados acumulam falhas e terminam com codigo nao zero; desinstaladores especiais verificam codigo de saida.
- O executor PowerShell deixou de aceitar exit != 0 quando stderr esta vazio.
- Scripts de remocao executados/agendados exigem caminhos sem reparse points e ACLs/ownership protegidos contra escrita por contas nao administrativas. Nao se alteram automaticamente ACLs de instalacoes antigas.
- Registo de tarefas verifica retorno, propaga falhas e nao elimina antecipadamente uma tarefa valida para a substituir. Eliminacao nao confunde AccessDenied com inexistencia.
- WIN-UN-220: LogonType interativo corrigido para 3. A factory do Scheduler e injetavel; os testes nao criam tarefas reais.

### Preferencias e configuracoes
- WIN3-PREF-310/311/312: escrita em ficheiro temporario no mesmo diretorio, flush e validacao JSON antes de File.Replace; backup .bak; recuperacao de JSON corrompido preservando o original; recusa de gravacao se nao for possivel ler/recuperar; sem fallback para TEMP.
- O lock de preferencias abrange as instancias do servico no mesmo processo. Nao e ainda um lock entre processos/sessoes.
- WIN3-SET-304/315: falhas de reg import e comandos sao propagadas.
- WIN3-CONF-313/314: grupos, features e ondas de alteracoes executam sequencialmente; importar nao termina indiscriminadamente o Explorer. Nao e uma transacao global com rollback de todas as definicoes.
- WIN3-STOP-316: fecho aguarda ate 15 segundos por operacoes acompanhadas pelo gestor de progresso; se continuarem ativas, mantem a app aberta. Excecoes propagadas pelo hook de cleanup impedem o fecho; o gestor antigo da geometria da janela ainda captura internamente os seus proprios erros. Tarefas de background nao acompanhadas continuam a exigir revisao propria.

### Arranque e residente
- WIN3-START-306/307: redirecionamento limitado a 10 segundos; ativacao despachada para mostrar a janela existente.
- WIN3-START-308: --background inicia o icone nativo sem construir MainWindow. A janela e criada apenas ao abrir a app; fechar volta ao icone quando o residente esta ativo; Sair usa o fluxo de fecho.
- Instancia unica por SID/sessao. Flags de arranque/saida nao roubam foco por iniciativa da segunda instancia.
- Novo controlo nas Definicoes, em ingles e portugues: ativar/desativar inicio elevado desta conta. A tarefa e AtLogOn, InteractiveToken=3, Highest=1, IgnoreNew, sem limite de execucao, AC/bateria, com reinicios limitados.
- A tarefa residente usa o executavel e diretorio de trabalho da instalacao protegida em Program Files; recusa Downloads/portateis, reparse points e ACLs/ownership inseguros. Nao usa SYSTEM nem altera UAC.
- Falha ao criar o icone provoca abertura visivel da janela.
- WIN-START-001: inicializacao de Windows Apps deixou de bloquear o overlay global no fim do arranque. Backup inicial e outras fases anteriores ainda podem demorar; nao foi medido TTI.
- Desinstalador pede remocao da tarefa desta conta e fecho via ativacao; retirado taskkill /f por nome. O ciclo completo de desinstalacao precisa de ensaio numa VM.

### Atualizador
- WIN3-UPD-303/309/322: atualizacao automatica exige instalacao protegida; staging exclusivo sob essa instalacao com ACL Administradores/SYSTEM; verificacao Authenticode da app instalada e instalador e correspondencia do certificado; SHA-256 verificado de novo antes do lancamento, com handle que impede escrita/substituicao do ficheiro durante verificacao.
- Sem assinatura valida do mesmo editor, o instalador nao e lancado. Builds personalizadas/portateis sem estas garantias exigem atualizacao manual. Renovacao do certificado tambem exige atualizacao manual.
- Override de instalador local limitado a DEBUG, sem dispensar verificacao.
- Lancamento direto com ArgumentList, sem encadear cmd.exe. O nosso script Inno suporta o pedido explicito de relancamento.
- Continua pendente fixar metadados/digest publicado de uma release especifica, verificacao da versao instalada e rollback de atualizacao. Nao foi ensaiada uma atualizacao real.

## Validacao

- Core: 169 testes aprovados.
- Infraestrutura selecionada para os percursos alterados: 271 testes aprovados, zero falhas e zero ignorados.
- Interface selecionada para fecho/importacao/arranque/definicoes/energia: 201 testes aprovados, zero falhas e zero ignorados.
- Total destas execucoes: 641 testes aprovados. Nao e a suite inteira do repositorio.
- Testes de energia usam uma implementacao nativa falsa, sem escrever nos planos deste computador.
- Testes de preferencias usam ficheiros isolados em TEMP, incluindo recuperacao, backup e concorrencia entre instancias.
- Foi validada a sintaxe do script de remocao gerado sem executar remocoes. Os processos PowerShell de teste executam apenas exemplos benignos/exit e parsing.
- Build WinUI Debug/Release e projeto de testes da UI compilados com Visual Studio MSBuild. SDK instalado: 10.0.26100.0; override CsWinRTWindowsMetadata usado apenas na compilacao. global.json aceita a feature band .NET 10 instalada.
- Contagens conferidas nos ficheiros TRX; hashes do executavel e DLL Release em AUDIT_VALIDATION.json.
- Resultados: tests/Winhance.Core.Tests/TestResults/audit-core.trx, tests/Winhance.Infrastructure.Tests/TestResults/audit-infrastructure.trx, TestResults/audit-ui.trx.
- O restauro/compilacao avisa de vulnerabilidades nas dependencias ja fixadas pelo projeto, incluindo System.Security.Cryptography.Xml/Pkcs 10.0.7. Nao foram atualizadas nesta alteracao; precisam de tratamento antes de distribuir uma release de producao.

## O que estes resultados nao demonstram

Nao foram instalados executaveis, criadas tarefas de inicio automatico reais, alterados planos de energia, removidas aplicacoes ou modificados componentes do Windows para testar estas melhorias. Nao houve reinicio/login/logoff, ensaio real da tray, UAC, bateria/suspensao, atualizacao assinada ou desinstalacao do produto. O instalador Inno nao foi compilado.

## Propostas maiores ainda nao implementadas

- Gestao completa de perfis persistentes, modos de energia Windows 11 AC/DC, reaplicacao por eventos, conflitos OEM/GPO e backup/exportacao .pow por operacao.
- Motor completo Deep Uninstall: identidade por tecnologia, inventario de residuos, preview de propriedade, quarentena, restauro e resultado tipado por item. Nao existe limpeza profunda automatica nesta build.
- Resultado tipado/confirmacao por cada item AppX/capability/feature e todos os scripts dedicados; verificacao multifonte e reinicios.
- Snapshot/cache single-flight completo, telemetria de tempos e metas p95 de arranque medidas.
- Transacoes globais de importacao, locks entre processos, recuperacao apos crash e diagnostico/reparacao assistida de instalacoes antigas.
- Ensaio de instalacao/atualizacao/desinstalacao e matriz real Windows 10/11.

Estes pontos nao foram marcados como concluidos so por constarem dos relatorios ou por a aplicacao compilar.

## Adição: ícone e três atalhos de energia escolhidos pelo utilizador

Implementado em 19-10-2026, a pedido do utilizador.

- Nas Definições existe a opção «Mostrar o ícone do Winhance junto ao relógio», independente do arranque automático.
- Em «Atalhos dos planos de energia», o utilizador escolhe três planos instalados e guarda a ordem dos atalhos. Inclui planos personalizados configurados no Winhance; não impõe os três planos padrão do Windows.
- Os atalhos guardam os GUIDs dos planos, não índices da interface nem correspondências por nome. Guardar os atalhos não ativa nem altera nenhum plano.
- O botão direito no ícone apresenta os três atalhos e assinala o plano atualmente ativo. Duplo clique continua a abrir a janela.
- Selecionar um atalho ativa o respetivo plano e confirma o resultado através da API do Windows. Não importa/recria planos, não aplica recomendações e não escreve valores AC/DC.
- Planos apagados/indisponíveis e atalhos por configurar ficam desativados. Operações da app em curso impedem a mudança pelo atalho.
- O menu atualiza a leitura de planos e estado a cada abertura. As definições incluem atualização da lista, mensagens de erro e confirmação de gravação.
- O ícone é mantido ao fechar a janela; «Sair do Winhance» termina a app. Quando o arranque automático está ativo, o ícone mantém-se obrigatório para garantir acesso ao residente oculto.
- Interface nova traduzida para português e inglês, com fallback inglês nas outras línguas.

Validação desta adição: 52 testes aprovados, dos quais 18 são novos testes do serviço de atalhos e os restantes são regressões de energia/preferências. Zero falhas/ignorados. Build Release compilada. Resultado em `tests/Winhance.Infrastructure.Tests/TestResults/tray-power-plans.trx`.

Não foi ativado um plano real deste computador nem foi ensaiado visualmente o novo menu do Explorer; os testes usam operações de energia simuladas. Os avisos de dependências já registados acima mantêm-se.

## Revisão do tempo de arranque

Data: 19-10-2026. A DLL instalada em Program Files correspondia à compilação anterior ao início desta revisão.

O último arranque real capturado mostrava 4449 ms entre a primeira mensagem gerida e a remoção do overlay: 17:47:14.856 a 17:47:19.305. A construção do host ocupou 810 ms; a preparação do log, incluindo diagnóstico e resolução dos serviços, ocupou 612 ms. Estes tempos são de um único arranque e não incluem a totalidade do carregamento nativo anterior nem a espera pelo UAC. Resumo preservado em STARTUP_BASELINE.json.

Alterações:
- Host de desktop explícito, sem carregar os providers de consola/EventLog, configuração de ambiente e watchers de appsettings que a aplicação não usa para as suas preferências.
- Abertura imediata do ficheiro de log; recolha WMI/CPU/GPU/TPM e limpeza de logs adiadas para uma tarefa após mostrar a janela. O diagnóstico continua disponível e é escrito uma vez.
- Janela mostrada/ativada antes de enfileirar a preparação global. Descoberta síncrona de definições executada fora do dispatcher, mantendo a pintura da janela livre.
- Reabertura da última secção realmente visitada. Se não houver uma preferência válida, abre Definições. O catálogo Software & Apps deixa de ser iniciado quando se abre outra secção.
- Hardware e existência das definições de energia são consultados uma vez e partilhados entre a vista filtrada por versão Windows e a vista sem esse filtro; os filtros continuam a ser respeitados.
- A primeira cópia de segurança e a ordem das fases de migração/manutenção foram preservadas. Não se colocam operações mutáveis de scripts a concorrer com uma interface já utilizável só para esconder a espera.
- Novos registos incluem duração da construção do host e da preparação; não foi inventada uma percentagem de melhoria.

Validação: 25 testes Core/logging/navegação, 64 testes de infraestrutura/energia e 191 testes de interface/arranque/fecho/energia: 280 aprovados, zero falhas/ignorados. Quinze casos são novos. Testes de logging isolados de ProgramData para não limpar ou substituir logs reais. Build Release compilada.

A nova versão ainda não foi medida num arranque real. A aplicação instalada e em execução não foi substituída; é necessário fechar o Winhance pela opção Sair e copiar todos os ficheiros da nova pasta Release para a instalação. O tempo posterior à alteração fica por medir. Nenhum plano ou valor de energia real foi alterado para testar estas otimizações.


## Reposição do último plano, entrada no arranque e resposta da interface

Data: 19-10-2026. Pedido explícito do utilizador: repor no início da sessão o último dos seus três planos escolhido no ícone ou na aplicação, melhorar a resposta durante o uso e tornar o arranque visível no Windows.

- O serviço dos atalhos guarda `LastSelectedPowerPlanGuid` apenas após uma escolha explícita de um plano atribuído aos três atalhos e confirmação do GUID ativo pela API do Windows. Escolher o plano já ativo também guarda a intenção. Descoberta e leitura do menu não guardam uma escolha; importação de configurações não é tratada como seleção manual da interface.
- A escolha pela secção Energia chama o mesmo mecanismo de persistência que o menu do ícone. Uma falha de gravação informa que o plano ficou ativo, mas não foi possível guardar a escolha para o próximo arranque.
- `--start-at-logon` repõe a escolha antes de disponibilizar o ícone/janela, evitando sobrescrever uma escolha feita pelo utilizador enquanto o arranque termina. Abrir manualmente a aplicação não repõe o plano. A preferência `RestorePowerPlanOnLogon` pode ser desligada nas Definições; por omissão fica ligada, conforme o pedido.
- Só repõe um GUID ainda instalado e associado aos atalhos. Não recria planos eliminados, não substitui pelo primeiro atalho e não modifica valores AC/DC nem aplica recomendações. É necessário escolher o plano uma vez após instalar a atualização para registar a intenção.
- O início automático regista `Winhance.lnk` na pasta Startup desta conta. O atalho apresenta o ícone do produto e executa `schtasks.exe /Run /TN` para a tarefa residente específica do SID. O processo auxiliar é minimizado e não deve tomar foco. A tarefa é executada a pedido, sem trigger paralelo de logon; a entrada de arranque do Windows passa a controlar o início automático.
- Mantém execução com token interativo do utilizador e privilégios mais altos, instalação protegida em Program Files e limites por conta. O descritor de segurança permite ao utilizador ler/executar a tarefa, reservando a sua alteração a Administradores/SYSTEM. O nome da tarefa não é obtido de configuração editável.
- Migra apenas a tarefa antiga existente e ativa com trigger de logon ativo. Não volta a criar automaticamente um atalho apagado depois da migração nem reativa tarefas/triggers desativados pelo utilizador. Falhas de registo do atalho tentam repor a definição anterior e o ficheiro anterior. Desativar remove o atalho e a tarefa.
- Definições apresenta se existe uma entrada e um botão para abrir `ms-settings:startupapps`. A indicação não finge ler o estado de ativação do Windows através de formatos privados de StartupApproved.
- Preparação/localização das definições e descoberta de estados deixam de executar as partes síncronas na interface. Aplicação das definições corre fora da interface, preservando a ordem interna das dependências. Criação/publicação dos ViewModels mantém a continuação da interface.
- Os módulos independentes de uma secção sobrepõem a descoberta de leitura, com inicialização da secção protegida contra chamadas concorrentes. Não foram paralelizadas operações de aplicação em lote.
- Foram retiradas as esperas fixas de 200 + 500 ms do refrescamento após mudança de plano: a ativação já confirma o GUID antes de publicar o evento.

Verificação da instalação: a DLL de Program Files ainda tinha SHA256 `561236FE03E32A64BB34E61FBB258BD9F4A5A801D85521917715E6200F33D7DB`, igual à baseline anterior às otimizações de arranque. A cópia instalada não foi substituída por este trabalho.

Validação automatizada desta revisão consta de AUDIT_VALIDATION.json e dos relatórios resident-ui.trx/resident-infrastructure.trx. O teste COM do Agendador valida a definição em memória com NewTask/XmlText, sem RegisterTask nem Run. Os testes de energia usam operações nativas simuladas. Não foi ativado nenhum plano real, alterado o arranque real, reiniciado o computador ou ensaiada visualmente a nova entrada de arranque. A melhoria de resposta ainda não tem uma medição posterior em uso real. Mantêm-se os avisos de dependências da compilação já descritos neste relatório.

Foi também lida a tarefa real instalada: Priority=7, Enabled=True. A nova definição especifica Priority=4 (CPU, I/O e memória normais para interface interativa), em vez do valor 7 predefinido de tarefa em background. A definição continua a ser validada pelo parser COM do Agendador no teste; não foi alterada a prioridade do processo/tarefa instalada para testar. Referência primária: https://learn.microsoft.com/en-us/windows/win32/taskschd/tasksettings-priority . Isto identifica um possível contributo para a lentidão, sem provar a sua contribuição no tempo observado.

Resultado final desta revisão: 150 testes de infraestrutura e 211 de interface, 361 aprovados, zero falhas/ignorados, incluindo 24 novos casos. Build Release concluída com prioridade normal explicitada. Hashes atualizados em AUDIT_VALIDATION.json. Não somar estes resultados a execuções históricas como se fossem testes distintos.

Uma abertura por segunda instância durante a espera de reposição fica pendente até a preparação terminar, para impedir que a janela permita uma nova escolha antes da reposição de arranque. A última compilação Release inclui esta proteção.


## Seleção limitada aos planos instalados

Data: 19-10-2026. Pedido do utilizador com imagem: apresentar apenas os planos assinalados a verde, instalados no sistema, na seleção do plano de energia.

A lista passa a ser construída exclusivamente a partir dos planos devolvidos pelo Windows. Não acrescenta os modelos predefinidos ausentes (as opções a laranja). Preserva os nomes dos planos instalados e a indicação do plano ativo; planos diferentes com o mesmo nome mantêm entradas distintas por GUID. Só repetições do mesmo GUID são eliminadas. Os índices são recalculados após ordenar os planos apresentados. Os atalhos da área de notificação já estavam limitados aos planos instalados.

Validação: 58 testes de seleção de planos, ativação e atalhos aprovados, zero falhas/ignorados, incluindo reforço dos testes existentes para excluir modelos ausentes, preservar nomes/GUIDs e não apresentar opções quando não existem planos. Resultado em tests/Winhance.Infrastructure.Tests/TestResults/installed-power-plans.trx. Nenhum plano real foi ativado, instalado ou eliminado. A cópia instalada em Program Files não foi substituída.


## Guardar e aplicar percentagens, modos e tempos por plano de energia

Data: 29-10-2026. Pedido: botão explícito para guardar os valores atuais e assegurar a sua aplicação. A instalação em Program Files correspondia à Release anterior no início deste trabalho (DLL SHA256 3E7837FD3D109B54C0C6FE0EA7C48CF13C54258F935A5AD8F5255C61AA527D87); o problema não foi atribuído a uma cópia instalada desatualizada.

Causas verificadas no código:
- O residente guardava o GUID do plano escolhido, sem guardar os valores AC/DC internos.
- As alterações AC/DC feitas durante uma aplicação pendente podiam ser ignoradas; callbacks numéricos descartavam alterações enquanto IsApplying estava ativo.
- Um modo nativo desconhecido era apresentado como a opção zero durante a atualização da interface. A aplicação de Custom também podia resolver para zero. As caixas AC/DC usavam posição visual em vez do valor da opção.

Alterações:
- Botão «Guardar e aplicar valores» na página Energia. Aguarda até dez segundos pela última edição/refrescamento, bloqueia a edição durante a gravação e regista a operação para o fecho seguro. Captura o plano apresentado e valida esse GUID novamente antes de escrever. Não ativa outro plano para fazer a gravação.
- Guarda os valores de energia editáveis presentes nos ViewModels do plano, incluindo percentagens, modos e tempos AC/DC. Exclui opções avançadas bloqueadas e opções gerais do Windows sem PowerCfgSettings. As mudanças individuais continuam a aplicar-se durante a edição; a persistência do perfil é explícita pelo botão.
- Snapshot por GUID em SavedPowerValueProfilesV1 nas preferências locais já gravadas atomicamente e com backup. Armazena valores nativos, identificadores de definição/subgrupo/setting, fonte AC/DC e data. Não armazena posições visuais como modos nem aplica recomendações.
- ReapplySavedPowerValues controla a reaplicação automática. Por omissão ativa, mas só há valores a reaplicar depois de um Guardar explícito. Atua na seleção do plano na app/ícone e em --start-at-logon. Abrir manualmente a app não reaplica perfis. Não existe um ciclo periódico que dispute continuamente definições com Windows/OEM/GPO.
- Escritor de perfis partilha o lock de PowerCfgApplier. Valida existência do plano e estado ativo, intervalos, versão do snapshot, endereços permitidos e duplicações. Lê todos os valores anteriores antes de escrever, usa sempre o GUID capturado, ativa esse plano e relê todos os valores depois da ativação.
- Persistência e aplicação são resultados distintos. Uma falha de armazenamento impede escritas nativas. Se a gravação tiver sucesso e a aplicação falhar, preserva os valores desejados para nova tentativa e informa «guardados, mas aplicação não confirmada». Tenta repor as escritas realizadas e verifica o restauro, incluindo depois da reativação; falhas de rollback são comunicadas. Falhas de reaplicação pelo ícone devolvem erro; no arranque há log e tentativa de notificação pelo ícone.
- Planos sem perfil não recebem valores de outros planos. Não importa/recria planos inexistentes. Computadores sem bateria não inventam nem escrevem DC.
- A fila de alterações conserva o último par AC/DC e evita que um evento de aplicação antigo substitua a edição pendente. Atualizações após mudanças de plano são sequenciadas; guardar aguarda esses refrescamentos para não capturar dados mistos.
- Modos não reconhecidos ficam como Custom/Personalizado. O perfil guarda o valor nativo observado; a aplicação individual de Custom preserva a fonte correspondente em vez de escrever zero. As caixas AC/DC passam a associar SelectedValue ao valor real da opção.

Limites da confirmação: a leitura da API demonstra os valores armazenados e aceites pelo Windows naquele momento. Não demonstra frequência efetiva do CPU, consumo, comportamento físico de drivers/hardware nem ausência de alterações futuras por software externo. A compilação mantém os avisos de dependências anteriormente registados. Não foram instalados ficheiros, ativados planos reais, registadas tarefas ou reiniciado o PC para estes testes. A interface foi compilada, sem ensaio visual nesta revisão.

Validação final de 29-10-2026: 102 testes de infraestrutura e 253 de interface, 355 aprovados, zero falhas/ignorados. Inclui 26 novos casos: 18 do serviço de perfis, 2 de preservação de Custom no aplicador, 2 de integração do ícone, 2 de alterações rápidas AC/DC, 1 de modo desconhecido e 1 de resolução das dependências. Foi corrigida uma expectativa antiga que codificava o fallback incorreto para zero. Snapshot passa por serialização/deserialização JSON nos testes de persistência. Build Release concluída; hashes em AUDIT_VALIDATION.json. Não somar execuções históricas como testes distintos.


## Correção do overflow ao guardar valores de energia

29-10-2026. Erro comunicado pelo utilizador através de captura: «Não foi possível guardar os valores: Arithmetic operation resulted in an overflow.» A DLL da instalação correspondia à compilação anterior. A causa estava na alteração anterior: ValidateSnapshot convertia para segundos o limite superior de power-harddisk-timeout (int.MaxValue minutos) usando um inteiro de 32 bits. O próprio limite causava overflow, independentemente de os valores pedidos serem pequenos. A falha ocorria antes da gravação do perfil.

Correção: cálculos e comparações dos limites em 64 bits. Os valores efetivamente pedidos continuam validados contra o intervalo nativo DWORD do Windows, com erro identificado por definição e AC/DC quando não representáveis. Não foram alterados percentagens, recomendações, perfis existentes ou a lógica de ativação.

Evidência: três testes novos reproduziram a falha antes da correção, com 0, 20 e 60 minutos (power-save-overflow-reproduction.trx). Depois da correção, os mesmos casos passam, incluindo reaplicação do perfil. Foram ainda testados um valor realmente não representável (sem sobrescrever o perfil anterior ou fazer escritas) e a gravação do catálogo completo, incluindo disco a 20 minutos e processador a 35%. Resultado final: 107 testes aprovados, zero falhas/ignorados (power-save-overflow-fix.trx), cinco novos casos. Release compilada. Não houve alteração ou ensaio de gravação real no plano deste PC; a instalação não foi substituída. Mantêm-se os avisos de dependências já registados.


## Edição explícita, preservação de zero e saída de progresso

29-10-2026. O utilizador reportou retorno de 0% para 5%, gravação demorada, saída de terminal vazia e retorno do valor antigo ao reabrir.

- Os campos numéricos só capturavam alterações enquanto tinham foco. Uma edição confirmada na perda de foco podia ficar sem ser transmitida ao ViewModel. A aplicação imediata também concorria com refrescamentos dos valores antigos. Os campos PowerCfg da página Energia passam a editar um rascunho, aplicado apenas pelo botão Guardar. Alterações nos modos seguem o mesmo comportamento. As restantes categorias preservam o comportamento anterior.
- Os NumberBox confirmam o texto numérico na perda de foco, incluindo zero, no rascunho correto (AC/DC/único). Leituras e eventos antigos não substituem um rascunho pendente. Após sucesso de Guardar, o rascunho fica limpo; ao mudar explicitamente de plano, carrega os dados do novo plano.
- A gravação já faz leitura nativa após ativação. Retirou-se a segunda descoberta completa de definições depois de Guardar, que prolongava a operação e podia voltar a publicar estados. Não foi medida a duração real posterior.
- TaskProgressDetail passa a receber TerminalOutput e progresso de preparação, armazenamento, aplicação por valor, ativação, confirmação e erro. O terminal apresenta trabalho real do serviço, sem simular comandos de shell.
- Com ReapplySavedPowerValues ativo, a abertura manual da app também reaplica o perfil explicitamente guardado do plano atualmente ativo. A escolha de outro plano no login continua limitada ao mecanismo existente; esta reaplicação não escolhe outro GUID. A opção e descrição da interface foram atualizadas.

Validação: 108 testes de infraestrutura e 254 de interface, 362 aprovados, zero falhas/ignorados. Dois novos testes cobrem rascunho 5→0 resistente a eventos/leituras antigas e JSON guardar→recriar serviço→reaplicar 0 com progresso de terminal. Release compilada. Não foi ensaiada a edição real no controlo WinUI nem modificada a instalação/plano de energia real. Mantêm-se os avisos de dependências anteriores. Evidência em power-draft-infrastructure.trx, power-draft-ui.trx e AUDIT_VALIDATION.json.


## Gravação automática após editar energia

29-10-2026. Pedido explícito: guardar automaticamente assim que um valor/opção seja alterado.

- Edições de energia confirmadas no NumberBox (incluindo perda de foco) e escolhas de modos publicam um evento de edição. A página subscreve apenas os ViewModels atuais e remove subscrições ao sair.
- A gravação automática usa a mesma operação de guardar, aplicar e verificar do botão. Começa após uma passagem da fila da interface para terminar a confirmação do campo. Aguarda outras operações em curso sem ciclo bloqueante, serializa as gravações e repete com a edição mais recente se esta chegar durante uma gravação. Não escreve valores de inicialização nem escolhas sem alteração.
- Cada edição tem uma versão. Uma gravação anterior só limpa o estado pendente se a versão ainda coincidir, preservando alterações posteriores, incluindo zero. A edição permanece disponível durante a gravação automática.
- A seleção de outro plano na página aguarda a gravação automática pendente. O fecho da aplicação aguarda as tarefas automáticas registadas, incluindo as que ainda estão na fila. O botão permanece como tentativa manual e a opção de reaplicar ao abrir/mudar plano mantém-se independente da gravação automática.
- A descrição da página passa a indicar gravação automática. Falhas continuam explícitas e não desencadeiam repetição infinita sem nova edição.

Testes novos verificam a notificação do zero, a preservação de uma edição nova quando termina uma gravação antiga e a espera do fecho por uma gravação na fila. Não houve ensaio visual nem alterações ao plano real ou à instalação durante a validação.

Resultado: 108 testes de infraestrutura e 256 de interface, 364 aprovados, zero falhas/ignorados. Dois novos casos. Release compilada e hashes atualizados. Mantêm-se os avisos de dependências anteriores.


## Diagnóstico real do mínimo de CPU e ligação do editor numérico

29-10-2026. O utilizador voltou a reportar mínimo a 5%, questionando se era necessário forçar o sistema.

Leituras reais, sem escrever energia: powercfg mostrou plano ativo c51adc05-52c5-4ab1-ba65-74dde71bf717 (Poupança de energia), mínimo permitido 0%, máximo 100%, valor AC=5 e DC=5. O perfil persistido da app também continha processor-min-state=5 para ambas as fontes. As DLLs instaladas coincidiam com a Release anterior. Isto identifica dados já guardados como 5, sem demonstrar uma rejeição de um pedido 0 pelo Windows.

A interface foi observada com a skill computer-use, mostrando os campos a 5. Não se conseguiu confirmar uma edição/gravação real através do controlo nesta sessão; não houve escrita no plano de energia. Foi preservada uma cópia local das preferências em artifacts/power-zero-repro (ignorada pelo Git).

Correção: os quatro NumberBox de energia passam de x:Bind OneWay a TwoWay. As alterações das propriedades numéricas publicam o evento de gravação automática quando DeferPowerValueApply está ativo, fora de uma atualização de sistema. A edição é versionada uma única vez mesmo quando também passa pelo método StagePowerNumericValue. O LostFocus passa a usar NumberBox.Value validado, sem reinterpretar Text que pode ainda conter a formatação anterior. O log inclui [PowerEdit] com os valores capturados, para distinguir edição, persistência e leitura posterior.

A compilação XAML gerou explicitamente UpdateTwoWay para AcNumericValue/DcNumericValue, atribuindo o valor numérico do controlo ao ViewModel. Dois testes novos cobrem a atribuição direta de zero sem eventos de foco e o contrato TwoWay dos quatro editores no XAML. Validação focada: 225 testes de interface aprovados, zero falhas/ignorados. A leitura de intervalo 0–100 não substitui um teste de escrita real de zero; essa aceitação não foi executada. Mantêm-se os avisos de dependências anteriores.

Release concluída e hashes atualizados em AUDIT_VALIDATION.json. A nova DLL não foi instalada. A confirmação de edição real e de escrita/releitura real de zero continua pendente.

## Exportação sem janela de destino

29-10-2026. O utilizador confirmou que Exportar não abria a janela para guardar. O log da instalação registou início da exportação às 21:00:48 e inventário de aplicações até 21:01:27, antes de chegar ao seletor de destino. O código também solicitava uma confirmação de ausência de aplicações selecionadas antes desse seletor.

- A exportação pede primeiro o destino. Cancelar não inicia descoberta de definições nem inventário de aplicações. Um backup só de definições dispensa a confirmação de aplicações em falta.
- A exportação normal usa as seleções já existentes, sem inicializar os catálogos de aplicações ainda não abertos. A cópia inicial automática mantém a descoberta de aplicações Windows instaladas.
- A leitura de definições ocorre fora da thread da interface. A recolha e conclusão aparecem no progresso/terminal quando este está livre, sem substituir uma operação já em curso.
- A janela nativa de guardar distingue o cancelamento explícito de um erro Windows. Os erros chegam ao diálogo de erro da exportação e os objetos COM são libertados.
- extras/install-local-build.ps1 prepara uma atualização local verificável a partir de App/ e manifest.json. Valida os ficheiros, exige a app fechada, preserva e confere a instalação anterior, copia as preferências e exporta os planos nativos antes de substituir ficheiros. Não termina processos à força nem altera/ativa planos. A execução com elevação e a aceitação visual continuam a exigir a execução pelo utilizador.

Foi criada uma cópia suplementar das preferências em Downloads/Backup_Winhance_Dados_20261029_210827.zip, incluindo uma leitura textual do plano ativo. Não é uma exportação completa .winhance nem contém planos .pow importáveis: a tentativa de exportação nativa nesta sessão não elevada devolveu 0x522. Os ficheiros .pow serão exportados pelo assistente quando executado pelo utilizador com elevação. Uma leitura real anterior durante esta correção mostrou mínimo de CPU AC=0 e DC=0; esta consulta não demonstra a edição de 10% referida anteriormente nem constitui um ensaio de restauração.

Validação concluída: 42 testes de interface direcionados a exportação/carregamento/configuração e janela de guardar aprovados, zero falhas/ignorados; quatro casos novos. Release compilada. O assistente foi validado em Windows PowerShell 5 com manifestos de múltiplos ficheiros (aceitação, rejeição de um ficheiro alterado e rejeição de caminho exterior) e os 735 ficheiros do pacote final foram conferidos contra os hashes da Release. O ZIP das preferências foi aberto e o JSON interno validado. Mantêm-se os avisos de dependências anteriores. A atualização elevada, a abertura visual da janela na instalação corrigida e a restauração real de um backup não foram executadas nesta sessão. Pacote preparado em Downloads/Atualizar_Winhance_Exportacao_20261029.

## Frequência do ecrã associada a planos de energia

07-11-2026. Pedido: alterar automaticamente os Hz do ecrã em determinados planos de energia.

- Nova secção expansível em Otimizações > Energia, com uma escolha por plano instalado e monitor. Não alterar é a opção inicial. As escolhas são guardadas imediatamente em DisplayRefreshProfilesV1; configurar um plano inativo não o ativa nem altera o ecrã. Um monitor desligado mantém a escolha guardada e pode ser retirado do perfil.
- A identidade usa a interface do monitor devolvida por EnumDisplayDevicesW, evitando aplicar a configuração a outro monitor apenas porque passou a ser DISPLAY1. Ecrãs duplicados sem controlo GDI independente e dispositivos remotos não são apresentados como controláveis.
- Frequências enumeradas apenas para a resolução, orientação, profundidade e modo de apresentação atuais. Usa EnumDisplaySettingsW e ChangeDisplaySettingsExW com CDS_TEST antes da alteração, verifica a leitura posterior e repõe o modo anterior em caso de falha ou de alteração indevida da geometria. O retorno de sucesso do controlador, por si só, não confirma os Hz.
- O monitor de mudanças subscreve PowerSettingRegisterNotification para GUID_ACTIVE_POWERSCHEME, os eventos internos de seleção e DisplaySettingsChanged. Agrupa notificações e serializa a aplicação, sem temporizador de consulta contínua. Também reaplica no início da app, depois da reposição de plano no login. A app tem de continuar em execução, podendo estar apenas no ícone junto ao relógio. Após uma falha, eventos de ecrã não repetem a tentativa/rollback em ciclo; uma nova ativação de plano ou um novo arranque permite outra tentativa.
- Sem perfis explicitamente configurados não há enumeração nem escrita de modos no arranque/mudança de plano. A enumeração na página é adiada até abrir a secção. A resolução atual não é substituída para satisfazer uma frequência guardada que deixou de estar disponível.
- Fonte técnica: https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-changedisplaysettingsexw e https://learn.microsoft.com/en-us/windows/win32/api/powersetting/nf-powersetting-powersettingregisternotification . GUID conferido no Windows SDK 10.0.26100.0 (winnt.h).

Validação inicial: 23 testes novos de serviço e fronteira nativa aprovados. Regressão direcionada de energia: 93 aprovados (inclui esses 23, não somar). A enumeração real, apenas em leitura, encontrou um monitor a 1920×1080/60 Hz, com frequências 60 e 144 Hz. Não foram alterados o plano ativo, os Hz ou as preferências reais do utilizador. Aceitação visual e ensaio físico de mudança de frequência continuam pendentes.

Validação final: 93 testes de infraestrutura e 157 de interface aprovados, 250 no total, zero falhas/ignorados. São 25 casos novos (23 de infraestrutura e dois de monitorização). Foram testados o agrupamento de notificações sem sobreposição, o registo nativo de notificações com serviço de ecrã simulado, a espera pelo fecho e a prevenção de ciclos após falhas/rollback. Compilações Debug e Release concluídas; a presença da implementação final foi conferida nos dois conjuntos de binários. Pacote em Downloads/Atualizar_Winhance_Hz_20261107 com 735 ficheiros conferidos por SHA-256. O assistente não foi executado com elevação e a instalação não foi substituída. Mantêm-se os avisos de dependências anteriores. Evidência em AUDIT_VALIDATION.json e TestResults/display-refresh-ui.trx e display-refresh-power-regression.trx.

## Escolha de Hz simplificada e organizada

07-11-2026. A pedido do utilizador, a secção deixa de repetir todos os monitores para todos os planos simultaneamente. Um seletor no topo permite configurar um plano de cada vez e abre inicialmente no plano ativo. A seleção serve para editar as preferências, sem ativar outro plano. Depois de guardar/atualizar, mantém a seleção pelo GUID; só escolhe outro se esse plano deixou de estar instalado.

Cada monitor surge num cartão com nome, Hz atuais e resolução em linhas separadas. Até cinco escolhas são apresentadas diretamente num grupo RadioButtons; com mais opções usa uma lista compacta. Não alterar permanece disponível, bem como a identificação de uma frequência guardada que deixou de estar disponível. Um texto distingue aplicação no plano ativo de uma preferência para um plano inativo. O comando de atualizar passa a ícone com legenda e nome acessível. Os textos principais ficam mais curtos.

A gravação automática continua a usar o serviço existente. Eventos de inicialização/realização dos seletores são ignorados, assim como escolhas iguais ao valor guardado. Os controlos são bloqueados enquanto se carrega, apresenta ou guarda uma seleção. Não se alteraram os serviços nativos, os perfis persistidos ou o monitor de mudanças de plano nesta revisão. Referência dos controlos nativos: https://learn.microsoft.com/en-us/windows/apps/develop/ui/controls/radio-button .

Validação: compilação Release da app e do projeto de testes concluída, 39 testes existentes aprovados, zero falhas/ignorados. Inclui ViewModel de energia, monitor de notificações e integração de arranque/fecho. Não foram adicionados testes que espelhem a disposição da interface. Textos de Hz conferidos em português e inglês (20 chaves). Pacote em Downloads/Atualizar_Winhance_Hz_Simples_20261107 com 735 ficheiros conferidos por SHA-256, assistente validado em modo de conferência sem instalar. Os avisos de dependências anteriores mantêm-se. A instalação, a aceitação visual e a edição real de Hz na nova disposição não foram executadas; estes testes não demonstram essa aceitação. Evidência em AUDIT_VALIDATION.json, TestResults/hz-ui-simple-release.trx e hz-ui-simple-release-build.log.

## Remoção da opção Não alterar nos Hz

07-11-2026. A pedido explícito do utilizador, foi removida a opção Não alterar do seletor de frequências, tanto nos botões como na lista compacta. Os seletores passam a conter apenas frequências numéricas; uma frequência guardada indisponível continua identificada como tal e não pode ser escolhida. Sem valor guardado, aparece Escolhe os Hz e não se atribui nem guarda uma frequência automaticamente. A escolha continua a usar o serviço de gravação existente. Foram removidas as chaves de texto sem utilização em português e inglês. Perfis existentes, serviços nativos e API interna de remoção de preferências não foram alterados.

Validação: Release compilada, verificada a ausência da opção e das chaves sem uso, validados os ficheiros JSON e o tipo numérico das escolhas. Não foram adicionados nem repetidos testes para esta remoção de interface. O mesmo pacote Downloads/Atualizar_Winhance_Hz_Simples_20261107 foi atualizado e os 735 ficheiros conferidos. Instalação e aceitação visual não executadas. Avisos de dependências anteriores mantêm-se. Evidência em AUDIT_VALIDATION.json e hz-remove-unchanged-release.log.

## Hz voltam a 144 após iniciar o PC

08-11-2026. O utilizador reportou 60 Hz guardados sem aplicação após reiniciar, mesmo com a app em execução. Verificou-se que a instalação correspondia à última compilação anterior, que o plano ativo era c51adc05-52c5-4ab1-ba65-74dde71bf717 e que o perfil de poupança continha 60 Hz para a mesma interface de monitor atualmente ligada. O log de 08-11 às 11:31:33 confirmava 60 Hz, mas uma consulta atual independente encontrou GDI=144 e sinal ativo QueryDisplayConfig=144,0034 Hz, com resolução 1920×1080. Não se identificou o processo que alterou a frequência; a divergência posterior à confirmação inicial está comprovada. As notificações, por si só, não garantiram nova verificação. Referência: WM_DISPLAYCHANGE é documentada em função da resolução (https://learn.microsoft.com/en-us/windows/win32/gdi/wm-displaychange).

- O monitor passa a rever os perfis explicitamente configurados após 5, 15 e 25 segundos e, depois, de 10 em 10 segundos. As três verificações de estabilização podem repetir uma tentativa falhada enquanto o controlador inicializa. Depois mantém a supressão de falhas até nova ativação explícita, evitando ciclos de alteração/rollback. O temporizador para ao sair.
- Sem perfis guardados, o temporizador não agenda a aplicação. Sem perfil para o plano ativo, não enumera os ecrãs. A confirmação periódica lê apenas o modo atual. Só enumera capacidades e escreve se encontrar uma frequência diferente da guardada; não produz logs repetidos para um valor já correto. A serialização e a verificação de plano ativo continuam a ser usadas.
- Foram adicionados quatro casos: leitura nativa leve sem enumeração de modos, correção de alteração posterior sem notificação, programação/ativação/desativação das revisões e limite das repetições de estabilização. Os simuladores de monitor passam a conservar a frequência aplicada, permitindo verificar a ausência de escritas redundantes.

Teste físico autorizado pelo pedido e pela preferência existente: uma ferramenta local usou os serviços nativos da compilação para aplicar exclusivamente os 60 Hz já guardados, após confirmar o plano ativo e a interface do monitor. Antes: GDI=144, sinal=144,0034 Hz. Depois: GDI=60, sinal=60,0190 Hz, resolução mantida em 1920×1080 e plano ativo inalterado. Não se editaram as preferências do utilizador nem se ativou outro plano. A confirmação usa QueryDisplayConfig com e sem consciência de frequências virtuais; ambos os caminhos concordaram. Evidência em artifacts/hz-startup-diagnosis, com cópia prévia das preferências. Este teste não constitui um novo reinício nem prova a execução da versão corrigida na instalação.

Validação: 95 testes de infraestrutura e 41 de interface aprovados, 136 no total, zero falhas/ignorados. Release compilada. Mantêm-se os avisos de dependências anteriores. A nova instalação e o ensaio de novo reinício continuam pendentes.

Pacote concluído em Downloads/Atualizar_Winhance_Hz_Arranque_20261108, com 735 ficheiros conferidos. Uma nova leitura cerca de três minutos após o teste físico continuou a mostrar GDI=60 e sinal=60,0190 Hz. Os perfis de Hz em UserPreferences.json coincidem com a cópia anterior ao diagnóstico. O temporizador novo ainda não foi executado na instalação real; a sua programação e correção de desvios foram validadas com relógio/sistema simulados.

## Confirmar uma vez e parar, sem vigilância dos Hz

08-11-2026. O utilizador rejeitou explicitamente a leitura contínua. Esta revisão substitui a reconciliação periódica anterior por ciclos pontuais: iniciar a app, guardar uma escolha e mudar efetivamente de plano. O primeiro ciclo de arranque começa após cinco segundos; uma confirmação termina o ciclo e elimina o temporizador. Se falhar ou ainda não houver monitor confirmado, permite no máximo três tentativas totais, com intervalos pontuais de cinco e dez segundos, e depois para. Não existe temporizador periódico.

- A confirmação da gravação publica DisplayRefreshProfileSavedEvent. Se a escolha pertence ao plano ativo e já foi confirmada, cancela tentativas anteriores sem ler novamente os Hz em segundo plano. Uma gravação inativa ou não persistida não interfere no plano ativo.
- Notificações nativas/internas do mesmo GUID são ignoradas, incluindo as notificações iniciais duplicadas. Uma mudança para outro plano e posterior regresso iniciam novos ciclos. A subscrição DisplaySettingsChanged foi removida: alterações gerais do ecrã, por si só, não reabrem um ciclo terminado.
- Resultados de operações antigas não podem terminar um ciclo de um plano mais recente nem reativar tentativas depois de uma gravação confirmada. Os trabalhos continuam serializados e o fecho cancela temporizadores/subscrições. As leituras explícitas para apresentar/atualizar a interface continuam a fazer parte da ação solicitada pelo utilizador.
- O resultado distingue um monitor ainda pendente de uma confirmação, evitando terminar prematuramente um ciclo quando o ecrã ainda não foi identificado.

Validação: dez testes do coordenador, incluindo paragem após a primeira coincidência mesmo que a frequência seja alterada externamente, deduplicação de plano, cancelamento por gravação, gravação inativa, tentativas limitadas, monitor pendente, concorrência, conclusão antiga, registo nativo e fecho. Regressão total: 95 testes de infraestrutura e 47 de interface aprovados, 142 no total, sem falhas/ignorados. Release compilada. Mantêm-se os avisos de dependências anteriores. Não se escreveram valores reais de energia/Hz nesta revisão. Instalação e novo reinício ainda não executados.


## Remover e desativar a atualização automática do Winhance

14-11-2026. A pedido do utilizador, foi removida a opção Procurar atualizações, incluindo o comando de menu, as notificações, os botões de instalação/reinício, o ViewModel e o seu registo. O arranque já não procura novas versões. O serviço de versão e a respetiva interface passam a fornecer apenas metadados locais: o pedido HTTP ao GitHub, as repetições, a descarga/staging do instalador, a execução do instalador e o override de desenvolvimento foram removidos do código. Não se conserva um comando oculto ou uma opção apenas desligada. A manutenção dos scripts locais incluídos na app e as funções de Windows Update são componentes distintos e foram preservadas.

Os testes da funcionalidade retirada foram removidos; os testes de leitura da versão local e de construção/uso da janela e do menu foram adaptados. Validação dirigida: 75 testes de infraestrutura e 133 de interface, 208 no total, sem falhas/ignorados. Inclui regressões de arranque, energia, Hz e exportação. Release compilada e símbolos do atualizador ausentes das DLL finais. O ambiente global tem agora apenas SDK 11; foi usado SDK Microsoft 10.0.114 isolado, conferido por SHA512, sem alterar global.json. Runtime distribuído mantido em 10.0.14. Os avisos de dependências anteriores mantêm-se.

Pacote preparado em Downloads/Atualizar_Winhance_Sem_Atualizacoes_20261114, com 735 ficheiros conferidos por SHA256 e validação CheckOnly aprovada. A instalação real, a confirmação visual e um novo reinício não foram executados. Não se alteraram preferências nem se escreveram valores reais de energia/Hz. O instalador manual preserva os ficheiros anteriores, as preferências e os planos antes de copiar a nova versão. Evidência em AUDIT_VALIDATION.json e artifacts/no-app-updates-20261114.
