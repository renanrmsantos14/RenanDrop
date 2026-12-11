# Unificar RenanClip no RenanDrop

- Nível: 3 (migra o histórico real do RenanClip e muda quem recebe a área de transferência)
- Etapa: 3 de 7 Spec e plano
- Próximo passo: spec, plano e revisão adversarial · sozinho
- Branch e PR: feat/unificar-renanclip · ainda não
- Protótipo: C, lista única com filtro (Tudo, Copiados, Arquivos)
- Go: pendente
- PROD: ainda não
- Atualizado: 11/12/2026 10:12

## Decisões
| Data | Decisão | Por quê | Quem decidiu |
|---|---|---|---|
| 11/12/2026 | Unir RenanClip e RenanDrop num app só, sem mudar as funções; RenanMeet e RenanTalk ficam fora | Mesmo pareamento, bandeja, serviço e atualizador em dobro | Renan |
| 11/12/2026 | Nome do app: RenanDrop | Mantém nome, ícone e autoupdate | Renan |
| 11/12/2026 | Área de transferência ligada em todos os aparelhos já pareados no RenanDrop, com chave por aparelho para desligar | Funcionar sem configurar; risco (tudo que se copia vai a todos) apresentado e aceito | Renan |
| 11/12/2026 | Provado o app novo, o RenanClip antigo é encerrado e sai do início automático no PC; histórico e repositório ficam | Caminho de volta | Renan |

## Levantamento
- Base proposta: RenanDrop (auto-release pronto). Atualizar por cima preserva o pareamento dele.
- Os dois protocolos são independentes (portas 47821 e 47823) e podem conviver no mesmo processo.
- A chave do RenanClip pode derivar da chave estática do par já pareado no RenanDrop: dispensa novo pareamento. Falta projetar e passar por revisão de segurança.
- No Android os applicationId são diferentes: o app novo não lê o histórico do RenanClip antigo. O PC reenvia os últimos 200 itens ao conectar.
- No PC, o histórico do RenanClip é copiado; o original não é apagado.
- Merge na main do RenanDrop publica e atualiza os aparelhos sozinho.

## Tarefas e provas
| # | Tarefa | Depende de | Cenário (ação → resultado) | Prova | Nível | Resultado |
|---|---|---|---|---|---|---|

## Ações críticas (só nível 3)
| # | Ação | Alvo real (ambiente, tabela, registros) | Simulação | Backup conferido | Plano de volta | Executada em |
|---|---|---|---|---|---|---|

## Pendências e fora de escopo
- O checkout local ~/Desktop/Projetos/RenanClip está com 97 alterações não commitadas (quase tudo exclusão) e 49 commits atrás: não mexer.

## Retro
-
