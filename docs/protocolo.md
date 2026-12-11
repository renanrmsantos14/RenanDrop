# Protocolo RenanDrop (v1)

Especificação para quem implementa outro cliente (o app Android em Kotlin segue este documento).
Referência de código: `core/src/{session,crypto,pairing,transfer,tailnet}.rs` e `core/src/clip/`. Tudo é TCP. Inteiros em big-endian.

## Primitivas (todas existem no JDK / Android API 26+)
| Uso | Algoritmo |
|---|---|
| Identidade do aparelho | par P-256 fixo; chave pública em SEC1 não comprimido (65 bytes) |
| `id` do aparelho | primeiros 16 bytes de `SHA-256(pública)`; em texto, hexadecimal (32 caracteres) |
| Acordo de chave | ECDH P-256 (segredo = coordenada X, 32 bytes) |
| Derivação | HKDF-SHA256 |
| Cifra | AES-256-GCM, etiqueta de 16 bytes, sem dados associados |
| Integridade de segmento | SHA-256 |

## Preâmbulo
Toda conexão começa com 6 bytes: `"RDRP"`, versão (`1`), tipo: `1` sessão, `2` pareamento, `3` sondagem (hello).

### Sondagem (tipo 3, sem cifra)
O servidor responde `[u32 tamanho][JSON {"id","name","v":1}]` e fecha. Serve só para achar o aparelho por IP ou nome (Tailscale e "adicionar por endereço"). Não revela segredo; o `id` já é público no mDNS.

## Pareamento (tipo 2): código curto de 6 dígitos
Mensagens em JSON com prefixo `[u32 tamanho]` (máximo 4096), campo `t`:
1. **A → B** `init{commit, name}`; `commit = hex(SHA-256(pubA ‖ nonceA))`, `nonceA` com 16 bytes aleatórios.
2. **B → A** `resp{public, nonce, name}` (hex; B revela a chave dele e o `nonceB`).
3. **A → B** `reveal{public, nonce}`; B confere o `commit`.
4. Os dois calculam `sas = SHA-256("RDSAS1" ‖ pubA ‖ pubB ‖ nonceA ‖ nonceB)`; o código mostrado é `(primeiros 4 bytes de sas como u32) mod 1.000.000`, com 6 dígitos e zeros à esquerda.
5. Cada pessoa compara o código nas duas telas e confirma. Cada lado envia `confirm{ok, mac}`:
   `mac = hex(HMAC-SHA256(HKDF(salt=sas, ikm=ECDH(minhaChave, chaveDoOutro), info="RenanDrop pair confirm"), papel ‖ ok ‖ sas))`, com `papel` = o byte ASCII `'A'` (0x41, quem iniciou) ou `'B'` (0x42, quem respondeu), `ok` = 1 byte (0/1) e `sas` os 32 bytes inteiros do hash. O MAC é comparado em tempo constante. Mensagens de pareamento: `public`, `nonce` e `mac` em hexadecimal.
6. Só se os dois `ok` forem verdadeiros e os MACs baterem, cada lado grava o outro como pareado.

O compromisso (`commit`) impede que quem está no meio escolha chaves que gerem o mesmo código; a chance de acertar é de 1 em 1.000.000 por tentativa e a pessoa vê o código divergir.

## Sessão (tipo 1): aperto de mão autenticado
Só aparelhos pareados passam. Chaves estáticas autenticam; chaves efêmeras dão sigilo futuro.
1. **Cliente → servidor**: preâmbulo + `hello = id(16) ‖ pubEfêmera(65) ‖ nonce(16)` (97 bytes).
2. **Servidor**: se o `id` não está pareado, envia `1` (`ST_NOT_PAIRED`) e fecha. Senão envia `0` + `srv = id(16) ‖ pubEfêmera(65) ‖ nonce(16)`.
3. `transcript = SHA-256(preâmbulo ‖ hello ‖ 0x00 ‖ srv)`. `ikm = ECDH(efêmeraA, efêmeraB) ‖ ECDH(estáticaA, estáticaB)`.
4. `c2s = HKDF(salt=transcript, ikm, info="RenanDrop c2s")`; `s2c = HKDF(salt=transcript, ikm, info="RenanDrop s2c")`.
5. Cada lado cifra com a chave da sua direção e envia um quadro `0xF0` com o `transcript`; o outro confere. Quem não tem a chave estática certa não consegue completar.

### Quadros cifrados
`[u32 n][tipo(1) ‖ corpo ‖ etiqueta(16)]`, `n` = tamanho do que vem depois. Nonce de 12 bytes = `0x00000000 ‖ contador u64` por direção (começa em 0, sobe a cada quadro). Máximo de 32 MiB de texto claro (cabe uma oferta com 200.000 itens). Limites da oferta: até 200.000 itens e 2^46 bytes por arquivo; fora disso o recebedor recusa.

Uma pista ociosa não é erro enquanto outra pista progride; sem progresso nenhum por 180 s a transferência falha (e o remetente tenta de novo com recuo 1, 2, 3, 5, 8, 13 e 20 s).
Tipos: `1` JSON, `2` dados, `0xF0` fim do aperto.

## Transferência
Mensagens JSON (tipo 1), campo `t` em snake_case:

| Mensagem | Sentido | Campos |
|---|---|---|
| `offer` | envia → recebe | `tid, from, items[{i,path,size,mtime,dir}], total, lanes, seg` (`seg` = 8.388.608) |
| `accept` | recebe → envia | `have` = faixas já recebidas `[arquivo, ini, fim)` em segmentos |
| `reject` | recebe → envia | `reason` |
| `join` / `joined` | pistas extras | `tid` |
| `seg` | envia → recebe | `f, s, len`; seguido de quadros de dados tipo 2 (≤ 256 KiB) somando `len` e de `seg_end{sha}` (SHA-256 em hex) |
| `seg_ack` / `seg_bad` | recebe → envia | `f, s` |
| `done` | envia → recebe | todos os segmentos foram confirmados |
| `complete` | recebe → envia | conferiu que não falta nada; só então o envio conta como concluído (senão `fail{reason}`) |
| `fail{reason}`, `cancel` | qualquer | encerram a transferência |

- Arquivos são cortados em **segmentos de 8 MiB**; cada segmento leva SHA-256 em `seg_end`; o receptor só confirma (`seg_ack`) se o hash bater (`seg_bad` → reenvia; na 4ª falha do mesmo segmento a transferência falha).
- **Paralelismo**: a primeira conexão faz `offer`; as demais (`lanes − 1`) abrem sessão e mandam `join{tid}`. Cada pista pede o próximo segmento livre; o receptor grava em posição (`pwrite`) num arquivo pré-alocado.
- **Retomada**: `tid` = primeiros 16 bytes (hex) de `SHA-256(idEnvia ‖ idRecebe ‖ para cada item: caminho ‖ 0x00 ‖ tamanho u64 ‖ mtime i64 ‖ dir u8)`, o mesmo para o mesmo conteúdo. O receptor guarda em `.renandrop-partial/<id8>-<tid>/` o bitmap de segmentos; ao receber de novo o mesmo `offer`, responde com `have` e o remetente só manda o que falta. Quedas de rede reconectam sozinhas (1, 2, 3, 5, 8, 13, 20 s).
- **Caminhos**: relativos, com `/`, incluindo a pasta de topo. O receptor recusa `..`, caminho absoluto, nomes reservados do Windows e caracteres inválidos (`sanitize_rel`). Conflito de nome vira `nome (2).ext`.
- **Pastas vazias** chegam como item `dir: true`.
- **Cancelamento**: `cancel` de qualquer lado; o receptor apaga o parcial.

## Pastas liberadas (puxar do PC)
O aparelho pareado pede; o PC só lê. Um pedido por conexão de sessão (tipo 1), sempre começando pelo cliente.

| Pedido (cliente → PC) | Resposta (PC → cliente) |
|---|---|
| `roots` | `roots_list{roots[{id,name}]}` |
| `list{root,path}` | `listing{entries[{name,dir,size,mtime}],truncated}` (pastas primeiro; no máximo 2.000) |
| `pull{root,path}` | `offer` com 1 arquivo e `lanes = 1`; daí segue a transferência normal **na mesma conexão**, com o PC no papel de quem envia (`accept` → `seg`… → `done` → `complete`) |
| qualquer um, recusado | `reject{reason}` |

- `root` é o id aleatório da pasta (16 caracteres hex), nunca um caminho do PC. `path` é relativo à pasta, com `/`; `""` é a própria pasta.
- **Duas chaves**: a pasta precisa estar em `shared_dirs` **e** o aparelho com `can_browse = true` (padrão `false`). Revogar qualquer uma vale no próximo pedido.
- **Caminho estrito**: o PC recusa (sem consertar) componente vazio, `.`, `..`, `\`, `:`, caractere de controle, nome com mais de 255 bytes e caminho com mais de 4.096. Depois resolve links (`canonicalize`) e exige que o alvo continue dentro da pasta; links que escapam somem da listagem e não se baixam. A pasta de perfil (chaves) nunca aparece.
- **Limites**: arquivo até 4 GiB; 60 pedidos por minuto por aparelho; um download por vez por aparelho.
- O download aparece no PC como envio (`Baixado pelo aparelho: <nome>`) e no cliente cai na pasta de recebidos.

## Área de transferência (canal `clip`)
Uma sessão (tipo 1) cuja primeira mensagem é `clip` vira um canal duradouro, de mão dupla, um por aparelho. Código de referência: `core/src/clip/`. Exemplos literais dos corpos JSON (tipo 1) abaixo; campo desconhecido é ignorado.

### O que cada aparelho guarda
Por aparelho **ligado**, em gravação atômica:
- `codigo`: 16 bytes aleatórios em 32 caracteres hex minúsculos, sorteados **a cada vez** que a chave daquele aparelho é ligada aqui;
- `visto`: o último `codigo` recebido do outro (nulo no começo);
- `desde`: marca de tempo (ms); só itens com `copiado_aqui >= desde` podem ir para ele.

Desligar ou desfazer o par apaga a entrada. A entrada só vale se o aparelho está pareado e `desde >=` a hora do pareamento. Não conseguiu ler: ninguém ligado. Não conseguiu gravar ao ligar ou ao trocar o código: não liga.

Por item do histórico: `copiado_aqui` = quando foi copiado **neste** aparelho (nulo se só foi recebido ou importado; apagar o item zera). Receber um item nunca o altera. No Android a pessoa pode copiar só para alguns aparelhos (folha do Compartilhar): o item guarda esses destinos e não entra no `inv` nem sai para os outros; copiar de novo sem escolher libera a todos. Um item recebido e depois copiado de novo aqui passa a ter.

`desde` e `copiado_aqui` saem do mesmo relógio, que só anda para frente: `max(agora, último + 1)`, iniciado com o maior dos dois já gravado. Assim acertar a hora do sistema não faz o passado parecer novo.

### Abertura
1. Cliente: aperto de mão normal e `{"t":"clip","code":"<codigo meu para ele>"}`.
2. Servidor: se está pausado, se o aparelho não está ligado aqui ou se o código não é válido, **fecha sem responder** (versão antiga faz o mesmo, por não conhecer a mensagem). Senão compara com `visto`: diferente (ou nulo) → `desde = agora`, `visto = code`, grava. Só depois responde `{"t":"clip_ok","code":"<codigo meu para ele>"}`.
3. Cliente: recebe `clip_ok` e faz a mesma comparação e gravação. Qualquer outra resposta = falha.
4. Os dois mandam `inv`.

**Um canal por aparelho.** Chegou outro com um já aberto: se os dois foram abertos pelo mesmo lado, o novo substitui o velho; se por lados diferentes, fica o aberto pelo aparelho de **menor id** (comparação do texto hex) e o outro é fechado. Canal velho que perdeu a permissão não conta.

**Quando ligar.** Os dois lados tentam, se ligado, sem pausa e sem canal. Falhou (inclusive versão antiga): espera 2, 4, 8 … até 300 s, por aparelho. Volta ao começo quando a descoberta vê o aparelho ou o endereço muda, ao ligar a chave, parear, tirar da pausa, ou depois de um canal que durou 30 s. Para não abrirem dois, o de maior id espera 1,5 s antes da primeira tentativa.

**Vida.** 15 s sem enviar nada: `ping`. 45 s sem receber nada: caiu. `ping` se responde com `pong`.

### Mensagens
| Mensagem | Significado |
|---|---|
| `{"t":"inv","items":[["<id>",<ts>],…]}` | até 200 itens mais novos que **podem** ir para o outro; `ts` = `copiado_aqui` |
| `{"t":"want","ids":["<id>",…]}` | peço estes (até 400). Pede quem não tem o item ou tem com `ts` (ou hora em que foi apagado) menor; item mais velho que a retenção não se pede |
| `{"t":"clip","id":"…","ts":1,"kind":"text","mime":"text/plain","name":"","size":3,"live":true,"text":"olá"}` | um item. `live: true` = acabou de ser copiado: aplicar na área de transferência; `false` = reposição: só entra na lista. `text` só em `kind:"text"`, até 1 MiB em UTF-8; `size` em bytes |
| `{"t":"ping"}`, `{"t":"pong"}` | manter vivo |
| `t` desconhecido | ignorar (versão futura) |

`kind`: `text`, `image` (sempre PNG, `name` vazio) ou `file`. Ao receber `live: true`, a hora do item é `max(ts, agora daqui)`.

**Id** = primeiros 16 bytes, em hex minúsculo, de `SHA-256(kind ‖ 0x00 ‖ name ‖ 0x00 ‖ conteúdo)`, com `name` vazio em texto e imagem. Quem recebe recalcula e descarta o que não bate.

**Blocos.** Em `image` e `file`, logo depois do `clip` vão quadros tipo `2` (dados): `id(16 bytes) ‖ posição u32 ‖ dados (até 256 KiB)`, em ordem, sem intercalar com outro `clip`. Posição inesperada ou dados além de `size` fecham o canal. Um `clip` novo descarta o anterior incompleto. Blocos de item recusado são ignorados.

### Regras de segurança (não são opcionais)
- **A cada quadro enviado** (inclusive cada bloco) e a cada item recebido, conferir: pareado, ligado, sem pausa, e os dois códigos do canal ainda iguais aos gravados. Falhou: fechar.
- A fila de envio guarda só ids; o conteúdo é lido na hora de escrever, e só se `copiado_aqui >= desde`. `want` de qualquer outro item é ignorado.
- Desligar, pausar, desfazer o par: fechar na hora; nada do que estava na fila sai.
- Recusar em silêncio, sem fechar: acima do teto configurado (padrão 10 MB), imagem que não é PNG ou passa de 50 milhões de pixels **pelo cabeçalho** (antes de decodificar), nome vazio, `.`, `..`, com `/`, `\`, `:`, caractere de controle ou mais de 255 bytes.
- Sem eco: o conteúdo aplicado pelo app não é cópia nova (ignorar o mesmo id por 4 s, além da proteção do sistema).

## Rotas (só para exibir)
O app mostra por onde a conexão foi: `lan` (10/8, 172.16/12, 192.168/16, link-local), `tailnet` (100.64.0.0/10 ou fd7a:115c:a1e0::/48), `local` (127/8) ou `internet`. A ordem de tentativa é LAN → tailnet. A cifra e o pareamento são os mesmos em qualquer rota.

## mDNS
Serviço `_renandrop._tcp.local.`, instância = `id` (32 hex), host `rd-<12 primeiros hex>.local.`, TXT: `id`, `n` (nome), `v` (`1`). Porta padrão `47821` (sobe até 20 portas se estiver ocupada).
