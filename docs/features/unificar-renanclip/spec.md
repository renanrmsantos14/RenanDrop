# Spec: RenanClip dentro do RenanDrop

## Objetivo
Um app só (RenanDrop, PC e Android) com envio de arquivos e área de transferência compartilhada, mantendo as funções dos dois.

## Fora de escopo
RenanMeet e RenanTalk; função nova; apagar o repositório, os dados ou o executável do RenanClip; conversar com o RenanClip antigo.

## Como
- **Uma conexão.** A área de transferência usa a porta, a descoberta, o pareamento e a sessão cifrada do RenanDrop (47821, ECDH efêmero + estático). A primeira mensagem cifrada `clip` abre um canal duradouro; nele correm as mensagens atuais do RenanClip (`inv`, `want`, `clip`, blocos, `ping`). Saem do RenanClip o pareamento, a descoberta, a porta e a cifra próprios. Versão antiga do RenanDrop recusa a mensagem e fecha; quem chamou espera cada vez mais (até 5 min) para tentar de novo.
- **Quem recebe.** Só aparelho pareado e com a chave "Área de transferência" ligada **nos dois lados**. Os já pareados na primeira abertura nascem ligados (decisão do Renan). A lista de desligados fica nos dados da área de transferência, não em `peers.json`, para voltar de versão não religar ninguém. Desligar ou desfazer o pareamento derruba o canal na hora; cada item e cada envio confere a permissão de novo.
- **Dados (PC).** `clip/historico.db` no perfil do RenanDrop, mesmo SQLite do RenanClip. Sem chaves dentro dele.
- **Trazer o histórico.** Com o RenanClip instalado, o app mostra "Trazer histórico e encerrar o RenanClip". Só o clique executa: (1) cópia consistente do SQLite antigo, aberto só para leitura; (2) confere `integrity_check` e contagem; (3) copia itens, lápides e ajustes, sem chaves nem aparelhos, numa transação; (4) encerra o processo que segura `renanclip.lock`, achado pelo PID (Restart Manager no Windows, `/proc/locks` no Linux) e só se o executável for o do RenanClip; (5) grava o valor do início automático num arquivo e o remove. Falhou antes do 4: nada muda. Enquanto o antigo roda, a área de transferência do app novo fica em espera, para não haver cópia em dobro.
- **Android.** O app novo não lê o histórico do antigo; o PC manda os últimos 200. O texto avisa para desinstalar ou desligar o RenanClip.
- **PC.** Janela única do RenanDrop. Ctrl+Alt+V abre a lista rápida num processo filho que morre ao fechar. A bandeja ganha "Pausar área de transferência".
- **Falha isolada.** Se a área de transferência não abrir, o envio de arquivos segue e a tela mostra o erro.

## Cenários de aceite
1. Copiei texto, imagem ou arquivo no PC A → aparece e dá para colar no B, e o item entra na lista com a hora.
2. No celular, compartilhar "Copiar nos aparelhos" ou tocar no bloco → vai para os PCs. "Enviar arquivo" segue como hoje.
3. Desliguei a chave de um aparelho → ele não recebe mais nada, nem o que já estava na fila, e não manda para cá. Desfazer o pareamento tem o mesmo efeito.
4. Aparelho não pareado → recusado antes de qualquer dado.
5. Filtros Tudo, Copiados e Arquivos e a busca (texto, nome, OCR) mostram só o que casa.
6. Ctrl+Alt+V → escolher cola no programa anterior.
7. Pausa, app ignorado, conteúdo marcado como sensível, retenção, fixar, apagar e limpar funcionam como no RenanClip.
8. Trazer histórico → mesma contagem de itens e fixados; original idêntico; antigo encerrado e fora do início automático. Repetir não duplica.
9. Voltar: abrir o RenanClip antigo funciona, com o histórico que tinha.
10. Envio de arquivos, pastas e navegação remota seguem passando nos testes atuais; um lado atualizado e o outro não também envia arquivo.

## Não pode acontecer
Vazar cópia a quem não está pareado e ligado; perder ou alterar o histórico original; encerrar processo que não seja o RenanClip; eco (um item indo e voltando); item apagado reaparecer por causa da migração; o envio de arquivos quebrar.

## Irreversível
Publicar (os aparelhos se atualizam sozinhos; volta só com versão nova) e o que já foi enviado a um aparelho (não se recolhe).
