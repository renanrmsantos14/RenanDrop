# Spec: puxar do PC pelo celular

## Objetivo
Fora de casa (Tailscale) ou na LAN, o celular navega pelas pastas que o dono do PC liberou e baixa um arquivo. Hoje os apps só empurram.

## Fora de escopo
- Puxar pasta inteira (só arquivo por vez nesta entrega).
- O PC navegar no celular; escrita, exclusão ou renomeação remota (somente leitura).
- Pastas liberadas no Android (o celular só pede; quem serve é o PC).

## Regras de segurança (centrais)
1. Nada liberado por padrão: lista branca `shared_dirs` vazia; cada pasta entra por ação explícita do dono e sai com "Revogar" (efeito na próxima requisição).
2. Duas chaves: a pasta está na lista branca **e** o aparelho pareado tem `can_browse = true` (padrão `false`, liga no menu do aparelho).
3. O cliente nunca manda caminho absoluto: manda `root` (id aleatório da pasta liberada) + caminho relativo com `/`. Componente vazio, `.`, `..`, `\`, `:`, NUL ou controle → recusa (sem "consertar").
4. Canonicaliza raiz e alvo; o alvo precisa ficar dentro da raiz canônica (bloqueia symlink que escapa). Na listagem, link que escapa ou arquivo especial não aparece.
5. Pull só de arquivo regular, até 4 GiB; listagem até 2.000 entradas (`truncated`).
6. Taxa: até 60 requisições por minuto por aparelho; um pull por vez por aparelho.
7. Só aparelhos pareados passam do aperto de mão (já existe). Cada pull aparece na fila e no histórico do PC.

## Protocolo (sessão tipo 1, primeira mensagem do cliente)
| Pedido | Resposta |
|---|---|
| `roots` | `roots_list{roots:[{id,name}]}` ou `reject` |
| `list{root,path}` | `listing{entries:[{name,dir,size,mtime}],truncated}` ou `reject` |
| `pull{root,path}` | `offer` (1 pista) e a transferência normal com papéis invertidos, na mesma conexão; ou `reject` |

## Cenários de aceite
1. PC sem pastas liberadas → celular autorizado vê lista vazia.
2. Aparelho pareado sem `can_browse` → `reject` em roots/list/pull.
3. Pasta liberada → celular lista, entra em subpasta, baixa arquivo com hash igual.
4. Revogar pasta → próxima list/pull nela é recusada.
5. `..`, caminho absoluto, `\`, `%2e%2e`-literal, NUL → recusados.
6. Symlink dentro da pasta apontando para fora → não aparece na listagem e pull recusado; symlink interno funciona.
7. Arquivo acima do limite → recusado. 61ª requisição no minuto → recusada.
8. Pull de pasta → recusado.
9. Android: tela de navegação com busca no nível atual, baixa para a pasta de recebidos.
