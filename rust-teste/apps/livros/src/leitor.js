// Roda dentro do capítulo (injetado pelo app; os scripts do próprio livro são bloqueados pela CSP).
// Põe o texto em colunas do tamanho da janela e vira páginas; avisa o app pelo chrome.webview.postMessage.
window.__wacosMontar = (cfg) => {
  const avisar = (m) => chrome.webview.postMessage(m);
  let w = window.__wacos;
  if (!w) {
    w = window.__wacos = { pagina: 0, total: 1, cfg };
    const estilo = document.createElementNS('http://www.w3.org/1999/xhtml', 'style');
    (document.head || document.documentElement).appendChild(estilo);
    w.estilo = estilo;
    w.ir = (k) => {
      w.pagina = Math.max(0, Math.min(w.total - 1, k));
      document.body.style.transform = 'translateX(' + -w.pagina * innerWidth + 'px)';
      avisar('p ' + w.pagina + ' ' + w.total);
    };
    w.prox = () => (w.pagina < w.total - 1 ? w.ir(w.pagina + 1) : avisar('prox'));
    w.ant = () => (w.pagina > 0 ? w.ir(w.pagina - 1) : avisar('ant'));
    // a página onde está a âncora (o sumário e as notas apontam para elas)
    w.ancora = (id) => {
      const e = document.getElementById(id) || document.getElementsByName(id)[0];
      if (e) w.ir(Math.floor((e.getBoundingClientRect().left + w.pagina * innerWidth) / innerWidth));
    };
    addEventListener('keydown', (e) => {
      if (e.ctrlKey || e.altKey || e.metaKey) return;
      if (['ArrowRight', 'ArrowDown', 'PageDown', ' '].includes(e.key)) { e.preventDefault(); e.shiftKey ? w.ant() : w.prox(); }
      else if (['ArrowLeft', 'ArrowUp', 'PageUp'].includes(e.key)) { e.preventDefault(); w.ant(); }
    });
    // um link para um ponto do mesmo capítulo vira a página (o navegador rolaria a página por conta própria)
    addEventListener('click', (e) => {
      const a = e.target.closest && e.target.closest('a');
      const h = a && a.getAttribute('href');
      if (h && h.startsWith('#')) { e.preventDefault(); w.ancora(decodeURIComponent(h.slice(1))); }
    });
    let soma = 0, depois = 0;
    addEventListener('wheel', (e) => {
      e.preventDefault();
      const agora = Date.now();
      if (agora < depois) return;
      soma += Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      if (Math.abs(soma) >= 60) { soma > 0 ? w.prox() : w.ant(); soma = 0; depois = agora + 220; }
    }, { passive: false });
    let t = 0;
    addEventListener('resize', () => {
      clearTimeout(t);
      t = setTimeout(() => window.__wacosMontar(w.cfg), 80);
    });
  } else {
    cfg = Object.assign({}, cfg, { fracao: cfg.fracao < 0 ? w.pagina / w.total : cfg.fracao });
  }
  w.cfg = Object.assign({}, cfg, { fracao: -1, fim: false, ancora: '' });
  const n = innerWidth >= 860 ? 2 : 1;
  const margem = n === 2 ? 40 : 28;
  const coluna = innerWidth / n - 2 * margem;
  w.estilo.textContent =
    'html{margin:0!important;padding:0!important;width:100vw!important;height:100vh!important;overflow:hidden!important;background:' + cfg.fundo + '!important}' +
    'body{margin:0!important;padding:24px ' + margem + 'px!important;box-sizing:border-box!important;width:100vw!important;max-width:none!important;' +
    'height:100vh!important;column-count:' + n + '!important;column-width:' + coluna + 'px!important;column-gap:' + 2 * margem + 'px!important;column-fill:auto!important;' +
    'background:transparent!important;color:' + cfg.tinta + '!important;font-size:' + cfg.letra + '%!important;line-height:1.55!important;overflow:visible!important}' +
    (cfg.trocarCores ? 'body *{color:inherit!important;background-color:transparent!important}' : '') +
    'a,a *{color:' + cfg.link + '!important}' +
    'img,svg,video{max-width:100%!important;max-height:calc(100vh - 64px)!important;object-fit:contain;break-inside:avoid}' +
    'pre,table{max-width:100%!important;white-space:pre-wrap}';
  document.body.style.transform = 'none';
  w.total = Math.max(1, Math.ceil((document.body.scrollWidth - margem - 4) / innerWidth));
  w.ir(cfg.fim ? w.total - 1 : Math.floor(Math.max(0, cfg.fracao) * w.total + 0.01));
  if (cfg.ancora) w.ancora(cfg.ancora);
};
