# Spec: Recentes e Ajustes no Android

## Objetivo
Na tela principal, dar para ler o nome do arquivo, entender o que aconteceu e agir sem decifrar erro técnico. Nos Ajustes, achar cada opção num grupo e mudar sem precisar salvar.

## Escolhas do Renan (08/12/2026)
- Recentes: direção A, cartões em dois andares.
- Ajustes: direção C, tela cheia, cada ajuste vale na hora.
- Falha que ficou só no histórico: "Enviar de novo" abre a escolha de arquivos já com o mesmo aparelho.

## Recentes
- Cartão: selo do tipo (extensão em até 4 letras, ou a quantidade quando são vários arquivos), nome em até 2 linhas, linha de sentido ("Recebido de X · tamanho · hora" / "Enviado para X · …"), ações numa linha própria embaixo.
- Ações: em andamento "Cancelar"; recebido "Abrir" e "Ver na pasta"; enviado sem ação; falha na memória "Tentar de novo"; falha só no histórico "Enviar de novo".
- Falha: título "Não chegou em X" (ou "Não foi recebido de X"), uma frase em português conforme a causa (sem resposta, recusado, cancelado, sem espaço, outro) e "Detalhes", que mostra o erro técnico original.
- Cabeçalhos "Hoje", "Ontem" e data (dd/MM) entre os cartões.
- Envios concluídos seguidos, com mesmo sentido, aparelho e resumo no mesmo dia, viram um cartão com "N vezes" e a hora do mais recente.
- O último cartão fica inteiro acima do botão Enviar ao rolar até o fim.

## Ajustes
- Tela cheia por cima da principal, com seta de voltar ("Voltar") e título. Voltar do sistema fecha. Sai o rodapé Salvar/Cancelar e sai o "Descartar alterações?" (não há rascunho).
- Grupos: Este aparelho (nome, pasta de recebimento), Recebimento (receber sem perguntar, iniciar com o aparelho), Rede (Tailscale, conexões paralelas), Aparência (tema), Bateria (só quando o sistema restringe).
- Interruptores, tema, conexões e pasta gravam ao tocar. Nome abre um diálogo com campo, Cancelar e OK.
- Nome, receber sem perguntar e conexões paralelas reiniciam o serviço: com transferência em andamento, pedem "Reiniciar o serviço?" antes de gravar; recusado, o controle volta ao valor anterior.
- Linhas com pelo menos 56dp, ajuda logo abaixo do título de cada linha.

## Fora do escopo
App do PC; miniatura de imagem; filtro Recebidos/Enviados; guardar arquivos para repetir envio antigo com um toque.

## Como provar
- Testes unitários (CI): agrupamento por dia, soma de repetidos, frase de erro por causa, selo do tipo.
- Emulador do CI (API 34 e 35): build debug aceita um extra de intent que semeia o histórico (recebido, enviado 3 vezes, falha, item de ontem). Prints claro e escuro de Recentes e de Ajustes, comentados no PR.
- Não se prova no CI: toque real no aparelho, "Enviar de novo" até o fim, reinício do serviço com transferência ativa. Ficam como QA do Renan no APK do PR.

## Tarefas
1. Lógica pura de Recentes (agrupar, somar, frase de erro, selo) com testes.
2. Cartão novo, cabeçalhos de dia, "Detalhes" e "Enviar de novo".
3. Ajustes em tela cheia com gravação na hora e confirmação de reinício.
4. Semeadura em debug, prints novos no smoke, skill verificar-app-android atualizada.
5. Revisão, qualidade, PR com antes/depois.
