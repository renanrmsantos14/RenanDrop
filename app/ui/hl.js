'use strict';
// Destaque do trecho encontrado na busca: sem acento e sem maiúsculas, como a busca do núcleo
// (store::fold; aqui remove qualquer acento, o que cobre os de lá), mas devolve as posições no
// texto ORIGINAL para marcar o trecho certo.
(function (root) {
  const foldStr = (s) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

  // Texto dobrado + mapa "posição dobrada → posição original".
  function foldMap(s) {
    let f = '';
    const map = [];
    let i = 0;
    for (const ch of s) {
      const x = foldStr(ch);
      for (let k = 0; k < x.length; k++) map.push(i);
      f += x;
      i += ch.length;
    }
    map.push(i);
    return { f, map };
  }

  // Todas as ocorrências de `q` em `s`, como [início, fim) no texto original.
  function findAll(s, q) {
    const fq = foldStr(q.trim());
    if (!fq || !foldStr(s).includes(fq)) return []; // a maioria das linhas sai aqui, sem montar o mapa
    const { f, map } = foldMap(s);
    const out = [];
    for (let at = f.indexOf(fq); at >= 0; at = f.indexOf(fq, at + fq.length)) {
      const a = map[at];
      const b = Math.max(map[at + fq.length], a + 1);
      out.push([a, b]);
    }
    return out;
  }

  // Recorte de até `width` caracteres que começa pouco antes da 1ª ocorrência (ou no começo,
  // sem ocorrência). Nunca volta para a linha anterior: a lista mostra só 2 linhas.
  const LEAD = 30;
  function snippet(s, q, width) {
    const hits = findAll(s, q);
    const a = hits.length ? hits[0][0] : 0;
    const from = a > 0 ? Math.max(s.lastIndexOf('\n', a - 1) + 1, a - LEAD) : 0;
    const to = from + width;
    const pre = from > 0 ? '…' : '';
    const shift = pre.length - from;
    return {
      text: pre + s.slice(from, to) + (to < s.length ? '…' : ''),
      hits: hits.filter(([x, y]) => x >= from && y <= to).map(([x, y]) => [x + shift, y + shift]),
    };
  }

  // Nós prontos para o DOM: texto puro com <mark> nos trechos (nunca innerHTML).
  function marked(doc, { text, hits }) {
    const out = [];
    let i = 0;
    for (const [a, b] of hits) {
      if (a > i) out.push(doc.createTextNode(text.slice(i, a)));
      const m = doc.createElement('mark');
      m.textContent = text.slice(a, b);
      out.push(m);
      i = b;
    }
    if (i < text.length) out.push(doc.createTextNode(text.slice(i)));
    return out;
  }

  const HL = { findAll, snippet, marked };
  if (typeof module === 'object' && module.exports) module.exports = HL;
  else root.HL = HL;
})(typeof window !== 'undefined' ? window : globalThis);
