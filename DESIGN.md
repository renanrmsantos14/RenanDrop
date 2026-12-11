# DESIGN: janela principal do RenanDrop (PC)

Fonte da verdade visual: `app/ui/style.css` (variáveis em `:root`). Nativo, discreto, um só azul.

## Cores (claro / escuro)
- Fundo `--bg` #f3f4f7 / #17181c; superfície `--surface` #fff / #24262c; secundária `--surface-2`.
- Texto `--text`, apoio `--muted`; borda `--border`. Destaque único `--accent` #2f6bff / #5d8dff.
- Estado: `--ok` verde (rede local, ligado), `--warn` âmbar (pausa, espera, aviso), `--bad` vermelho (erro, apagar). Aviso de versão nova é informação, não estado: usa `--accent`.
- Tema automático pelo sistema; Claro e Escuro nos ajustes. Nunca cor fixa fora das variáveis.

## Tipos
- `system-ui` (Segoe UI no Windows). Título 20/700; seção e modal 17/650; corpo 14; apoio e hora 12; selo de versão 11.
- Texto copiado: máximo 2 linhas, quebra em qualquer ponto, sempre `textContent`.

## Espaçamento e cantos
- Base 4 px: 4, 8, 10, 12, 16, 20. Página com 16 px de margem; linha da lista 10 x 12 px, mínimo 56 px.
- Cantos: cartão e lista 14 px; modal 16; botão e campo 10; pílula e busca 99; ícone da linha 10.
- Largura mínima da janela 380 px sem rolagem lateral; a grade de aparelhos quebra sozinha.

## Movimento
- Curva `--ease` cubic-bezier(.2,.7,.2,1); 100 a 200 ms, só `transform` e `opacity`.
- Clique pressiona (`scale(.97)`); modal, menu e gaveta entram em 140 a 200 ms; sem animação em ações de teclado.
- `prefers-reduced-motion` zera tudo.

## Voz do texto
- Português do Brasil, direto, sem culpa: "Nada por aqui ainda", "Pausada: nada é copiado, enviado nem recebido".
- Erro diz o que houve e o que fazer; botão "Tentar de novo". Confirmação destrutiva diz o que fica ("os fixados ficam").

## Acessibilidade
- Foco visível 2 px `--accent`; interruptor = `role="switch"`; modal e gaveta fecham com clique fora, X e Esc.

## Android
- Mesma lista do PC: aparelhos no topo, depois "Recentes" com busca, filtro Tudo / Copiados / Arquivos, Pausar e Limpar; mantém o visual atual do app (cartões 14 dp, pílulas, tema claro e escuro).
- Copiado: ícone ou miniatura, trecho, "origem · hora" e três ações (Copiar, Fixar, Apagar), alvo de 48 dp com o texto como rótulo de leitor de tela.
- Folha do Compartilhar ("Compartilhar com…"): aparelhos marcáveis, uma linha apagada que explica ou avisa, e dois botões de mesma largura: Copiar (secundário) e Enviar (primário). Copiar indisponível fica apagado com o motivo na linha; o resultado troca o conteúdo da folha.
- Interruptor "Área de transferência" dentro do cartão do aparelho pareado: segue ativo com o aparelho fora da rede, para dar sempre para desligar.
