# Spec: RenanClip dentro do RenanDrop

## Objetivo
Um app só (RenanDrop, PC e Android) com envio de arquivos e área de transferência compartilhada, mantendo as funções dos dois.

## Fora de escopo
RenanMeet e RenanTalk; função nova; apagar o repositório, os dados ou o executável do RenanClip; conversar com o RenanClip antigo.

## Como
- **Uma conexão.** A área de transferência usa a porta, a descoberta, o pareamento e a sessão cifrada do RenanDrop (47821, ECDH efêmero + estático). A primeira mensagem cifrada `clip` abre um canal duradouro; nele correm as mensagens atuais do RenanClip (`inv`, `want`, `clip`, blocos, `ping`). Saem do RenanClip o pareamento, a descoberta, a porta e a cifra próprios. Versão antiga do RenanDrop recusa a mensagem e fecha; quem chamou espera cada vez mais (até 5 min) para tentar de novo.
- **Quem recebe.** Só aparelho pareado e ligado **nos dois lados**. A lista de **ligados** fica em `clip/aparelhos.json` (`id → desde, código próprio, último código visto`), gravada inteira e de forma atômica. Só na primeira abertura (arquivo nunca existiu, marcado também em `config.json`) ela nasce com todos os já pareados. Arquivo ilegível ou sumido depois disso = ninguém ligado, com aviso. Aparelho pareado depois entra ligado a partir do pareamento, dos dois lados (decisão do Renan), e a tela de pareamento avisa e permite desligar ali mesmo. Desligar ou desfazer o pareamento tira da lista e derruba o canal na hora; a permissão é conferida a cada envio e a cada item recebido. Entrada só vale se o aparelho está em `peers.json` e o "desde" não é anterior ao pareamento.
- **O que cada um recebe.** Cada item guarda a hora da última vez em que foi **copiado neste aparelho** (`copiado_aqui`); recebimento nunca a altera. `inv`, `want` e o envio ao vivo só entregam itens com `copiado_aqui` a partir do "desde" daquele aparelho, sem repassar o que veio de outro; pedido por item fora disso é ignorado. Ligar de novo conta do zero nos dois lados: a abertura do canal leva um código sorteado a cada vez que a chave é ligada; código diferente do último visto reinicia o "desde" do outro lado antes de qualquer envio. Item importado fica sem `copiado_aqui`: nunca é enviado, até ser copiado de novo.
- **Pausar** fecha os canais e não abre outros: nada sai nem entra.
- **Dados (PC).** `clip/historico.db` no perfil do RenanDrop, mesmo SQLite do RenanClip, sem chaves dentro.
- **Trazer o histórico.** Com o RenanClip instalado, o app mostra "Trazer histórico e encerrar o RenanClip". Só o clique executa, nesta ordem: (1) encerra o processo que segura `renanclip.lock`, achado pelo PID (Restart Manager no Windows, `/proc/locks` no Linux, sem abrir o arquivo) e só se o executável for o do RenanClip; (2) copia o banco (`.db`, `-wal`, `-shm`) para uma pasta temporária e abre só a cópia; (3) `integrity_check` e contagem; (4) numa transação, traz itens, fixados e lápides; o que já existe aqui, vivo ou apagado, vence (fixado em qualquer um dos dois fica fixado), e os ids já importados ficam registrados para nunca voltarem; ajustes só na primeira vez e só os ainda no padrão aqui, sem pausa, nome, início automático nem atualização; apps ignorados se somam; valem a maior retenção e o maior teto, já em memória, com a limpeza suspensa durante a importação; (5) grava num arquivo o valor do início automático e o remove. Falhou no 2 a 4: desfaz a transação, reabre o antigo e mostra o erro.
- **Antigo aberto.** Enquanto a trava dele está presa (conferida a cada 5 s; no Windows a conferência abre a trava por um instante), a área de transferência do app novo fica em espera, com aviso fixo na janela e na bandeja.
- **Falha isolada.** Sem abrir, o envio de arquivos segue e a tela mostra o erro. Marcador "iniciando" em disco: se a última subida não passou de 60 s, o app abre com a área de transferência desligada e um botão para tentar; toda saída limpa, inclusive a da atualização, apaga o marcador. Imagem recebida acima de 50 MP é recusada antes de decodificar.
- **Sem eco.** Windows e Linux ignoram a alteração da área de transferência feita pelo próprio app (número de sequência e dono), não só pelo id.
- **Android.** O app novo não lê o histórico do antigo; a lista começa vazia e enche a partir da atualização. O texto avisa para desinstalar ou desligar o RenanClip.
- **PC.** Janela única do RenanDrop. Ctrl+Alt+V abre a lista rápida num processo filho que morre ao fechar. A bandeja ganha "Pausar área de transferência".

## Cenários de aceite
1. Copiei texto, imagem ou arquivo no PC A → aparece e dá para colar no B, e o item entra na lista com a hora.
2. No celular, tocar no bloco → vai para os PCs. Compartilhar › RenanDrop abre uma folha: escolha os aparelhos e toque em Copiar (área de transferência) ou Enviar (arquivo).
3. Desliguei a chave de um aparelho → ele não recebe mais nada, nem o que já estava na fila, e não manda para cá. Desfazer o pareamento tem o mesmo efeito.
4. Aparelho não pareado → recusado antes de qualquer dado.
5. Filtros Tudo, Copiados e Arquivos e a busca (texto, nome, OCR) mostram só o que casa.
6. Ctrl+Alt+V → escolher cola no programa anterior.
7. Pausa, app ignorado, conteúdo marcado como sensível, retenção, fixar, apagar e limpar funcionam como no RenanClip.
8. Trazer histórico → mesmas linhas (itens, fixados, lápides) na cópia e aqui; nenhuma linha do original muda; nada vai a outro aparelho; antigo encerrado e fora do início automático. Repetir não duplica.
9. Voltar: abrir o RenanClip antigo funciona, com o histórico que tinha; o app novo percebe e entra em espera com aviso.
10. Envio de arquivos, pastas e navegação remota seguem passando nos testes atuais; um lado atualizado e o outro não também envia arquivo.

## Não pode acontecer
Vazar cópia a quem não está pareado e ligado; perder ou alterar o histórico original; encerrar processo que não seja o RenanClip; eco (um item indo e voltando); item apagado reaparecer por causa da migração; o envio de arquivos quebrar.

## Irreversível
Publicar (o aviso de versão nova aparece nos aparelhos; volta só com outra versão, instalada em cada um) e o que já foi enviado a um aparelho (não se recolhe).
