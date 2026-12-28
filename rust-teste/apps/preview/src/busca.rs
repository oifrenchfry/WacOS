//! Selecionar e buscar no texto, como no Pré-Visualização do Mac: arrastar em cima do texto seleciona (fora dele o
//! arrasto continua movendo a página), duplo clique pega a palavra, Ctrl+A tudo, Ctrl+C copia. Ctrl+F ou a lupa abre a
//! busca; Enter / Shift+Enter andam pelos resultados. O texto vem de leitor.rs; as contas, de texto.rs.

use super::*;
use comum::campo::TextField;
use comum::ctxmenu;
use texto::{Palavra, Pos};

/// (página, posição na página)
type Ponta = (usize, Pos);
const FIM: Pos = (usize::MAX, usize::MAX);
const BARRA_W: f32 = 360.0;
const BARRA_H: f32 = 36.0;

#[derive(Clone, Copy, PartialEq)]
enum Botao {
    Anterior,
    Proximo,
    Fechar,
}

#[derive(Default)]
pub struct Estado {
    /// (onde o arrasto começou, onde está)
    sel: Option<(Ponta, Ponta)>,
    pub selecionando: bool,
    aberta: bool,
    campo: TextField,
    achados: Vec<(usize, Pos, Pos)>,
    atual: usize,
    /// a página em que a busca começou: o primeiro resultado é dali para a frente
    inicio: usize,
    copiar_depois: bool,
    sem_leitura: bool,
    area: RectF,
    botoes: Vec<(Botao, RectF)>,
}

/// há texto para selecionar: não marcando, e a imagem como foi aberta ou já girada de vez, sem animar
fn pode() -> bool {
    let a = a();
    !a.pages.is_empty() && !a.markup && (a.pdf || GIF.get().is_none())
}
fn palavras(i: usize) -> &'static [Palavra] {
    a().pages.get(i).and_then(|p| p.palavras.as_deref()).unwrap_or(&[])
}

/// pede a leitura da página, uma vez
pub fn pedir(i: usize) {
    if i >= a().pages.len() || a().pages[i].palavras.is_some() || a().pages[i].lendo {
        return;
    }
    let fonte = if a().pdf { leitor::Fonte::Pdf(edicao::arquivo()) } else { leitor::Fonte::Imagem(a().img.px.clone(), a().img.w, a().img.h) };
    let p = &mut a().pages[i];
    p.lendo = true;
    leitor::pedir(leitor::Pedido { gen: a().gen, pagina: i, w: p.w, h: p.h, fonte });
}
/// todas, a partir da atual (o leitor faz o pedido mais novo primeiro: entram de trás para a frente)
fn pedir_tudo() {
    let n = a().pages.len();
    if n == 0 {
        return;
    }
    let de = current_page();
    for k in (0..n).rev() {
        pedir((de + k) % n);
    }
}
pub fn chegou(l: leitor::Lido) {
    if l.gen != a().gen || l.pagina >= a().pages.len() {
        return;
    }
    let p = &mut a().pages[l.pagina];
    if (p.w, p.h) != (l.w, l.h) {
        return; // a imagem foi recortada ou girada no meio da leitura
    }
    if l.palavras.is_none() {
        a().texto.sem_leitura = true;
    }
    p.palavras = Some(l.palavras.unwrap_or_default());
    p.lendo = false;
    if a().texto.aberta {
        juntar(l.pagina);
    }
    if a().texto.copiar_depois {
        copiar();
    }
    invalidate();
}
/// a imagem mudou (recorte, giro): o texto lido não vale mais
pub fn esquecer() {
    // o que ainda estiver sendo lido é da imagem de antes
    a().gen += 1;
    leitor::GERACAO.store(a().gen, Ordering::SeqCst);
    for p in a().pages.iter_mut() {
        p.palavras = None;
        p.lendo = false;
    }
    a().texto.sel = None;
    a().texto.achados.clear();
    a().texto.copiar_depois = false;
}
/// outro documento
pub fn novo_documento() {
    a().texto = Estado::default();
    leitor::GERACAO.store(a().gen, Ordering::SeqCst);
}

// ---- seleção

/// (x, y) da janela em cima de uma linha de texto: (página, ponto na página)
fn no_texto(x: f32, y: f32) -> Option<(usize, Ponto)> {
    if !pode() || y <= a().tb || x < side_w() {
        return None;
    }
    let (pg, at) = page_at(x, y)?;
    let pg = pg as usize;
    texto::sobre_texto(palavras(pg), at.x, at.y).then_some((pg, at))
}
/// a página na altura de `y` (ou a mais perto) e o limite mais perto do ponteiro nela
fn ponta_em(x: f32, y: f32) -> Option<Ponta> {
    let z = zoom();
    let (i, r) = (0..a().pages.len())
        .filter_map(|i| Some((i, page_rect(i as i32)?)))
        .min_by(|a, b| {
            let d = |r: &RectF| (r.top - y).max(y - r.bottom).max(0.0);
            d(&a.1).total_cmp(&d(&b.1))
        })?;
    pedir(i);
    let p = texto::posicao(palavras(i), (x - r.left) / z, (y - r.top) / z)?;
    Some((i, p))
}
/// botão do mouse: true se começou (ou estendeu) uma seleção de texto
pub fn apertou(x: f32, y: f32, shift: bool) -> bool {
    if shift && pode() && a().texto.sel.is_some() {
        if let Some(p) = ponta_em(x, y) {
            a().texto.sel = a().texto.sel.map(|(de, _)| (de, p));
            a().texto.selecionando = true;
            invalidate();
            return true;
        }
    }
    let Some((pg, at)) = no_texto(x, y) else {
        if a().texto.sel.take().is_some() {
            invalidate();
        }
        return false;
    };
    let Some(pos) = texto::posicao(palavras(pg), at.x, at.y) else { return false };
    a().texto.sel = Some(((pg, pos), (pg, pos)));
    a().texto.copiar_depois = false;
    a().texto.selecionando = true;
    invalidate();
    true
}
pub fn arrastou(x: f32, y: f32) {
    let (_, vh) = view_size();
    // perto das bordas a página rola junto
    if y < a().tb + 12.0 {
        scroll(0.0, -30.0);
    } else if y > a().tb + vh - 12.0 {
        scroll(0.0, 30.0);
    }
    if let Some(p) = ponta_em(x, y) {
        a().texto.sel = a().texto.sel.map(|(de, _)| (de, p));
        invalidate();
    }
}
pub fn soltou() {
    a().texto.selecionando = false;
    if a().texto.sel.is_some_and(|(de, ate)| de == ate) {
        a().texto.sel = None;
    }
    invalidate();
}
pub fn duplo(x: f32, y: f32) -> bool {
    let Some((pg, at)) = no_texto(x, y) else { return false };
    let Some(pos) = texto::posicao(palavras(pg), at.x, at.y) else { return false };
    let (de, ate) = texto::palavra(palavras(pg), pos);
    a().texto.sel = Some(((pg, de), (pg, ate)));
    invalidate();
    true
}
pub fn selecionar_tudo() {
    if !pode() {
        return;
    }
    a().texto.sel = Some(((0, (0, 0)), (a().pages.len() - 1, FIM)));
    pedir_tudo();
    invalidate();
}
fn limites() -> Option<(Ponta, Ponta)> {
    let (x, y) = a().texto.sel?;
    Some(if x <= y { (x, y) } else { (y, x) })
}
fn na_pagina(i: usize, de: Ponta, ate: Ponta) -> (Pos, Pos) {
    (if i == de.0 { de.1 } else { (0, 0) }, if i == ate.0 { ate.1 } else { FIM })
}
/// copia a seleção (se faltam páginas por ler, copia quando chegarem)
pub fn copiar() -> bool {
    let Some((de, ate)) = limites() else { return false };
    if (de.0..=ate.0).any(|i| a().pages.get(i).is_some_and(|p| p.palavras.is_none())) {
        a().texto.copiar_depois = true;
        for i in (de.0..=ate.0).rev() {
            pedir(i);
        }
        return true;
    }
    a().texto.copiar_depois = false;
    let partes: Vec<String> = (de.0..=ate.0)
        .map(|i| {
            let (x, y) = na_pagina(i, de, ate);
            texto::trecho(palavras(i), x, y)
        })
        .filter(|s| !s.is_empty())
        .collect();
    if !partes.is_empty() && comum::util::clipboard_set_text(a().hwnd, &partes.join("\r\n")) {
        a().copiado = true;
        unsafe {
            SetTimer(a().hwnd, T_COPIADO, 1400, None);
        }
        invalidate();
    }
    true
}
/// os retângulos de cada linha selecionada, por página (para destacar, sublinhar e riscar)
pub fn retangulos_da_selecao() -> Vec<(usize, Vec<(f32, f32, f32, f32)>)> {
    let Some((de, ate)) = limites() else { return Vec::new() };
    (de.0..=ate.0)
        .filter_map(|i| {
            let (x, y) = na_pagina(i, de, ate);
            let m = texto::marcas(palavras(i), x, y);
            (!m.is_empty()).then_some((i, m))
        })
        .collect()
}
pub fn limpar_selecao() {
    a().texto.sel = None;
    invalidate();
}
/// há texto selecionado
pub fn selecionado() -> bool {
    a().texto.sel.is_some()
}
pub fn menu(x: i32, y: i32) {
    if !pode() || a().texto.sel.is_none() {
        return;
    }
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(a().hwnd, &mut p);
    }
    let mut itens = vec![ctxmenu::Item::new(tr("Copiar"), 1).shortcut("Ctrl+C"), ctxmenu::Item::new(tr("Selecionar Tudo"), 2).shortcut("Ctrl+A")];
    if a().pdf {
        itens.push(ctxmenu::Item::sep());
        itens.push(ctxmenu::Item::new(tr("Destacar"), 3).shortcut("Ctrl+Shift+H"));
        itens.push(ctxmenu::Item::new(tr("Sublinhar"), 4));
        itens.push(ctxmenu::Item::new(tr("Riscar"), 5));
    }
    match ctxmenu::show_items(a().hwnd, p, &itens) {
        1 => {
            copiar();
        }
        2 => selecionar_tudo(),
        3 => {
            marca::destacar(T_DEST);
        }
        4 => {
            marca::destacar(T_UNDER);
        }
        5 => {
            marca::destacar(T_STRIKE);
        }
        _ => {}
    }
}

// ---- busca

pub fn abrir() {
    if a().pages.is_empty() {
        return;
    }
    if a().markup {
        set_markup(false);
    }
    a().texto.aberta = true;
    let n = a().texto.campo.text.len() as i32;
    a().texto.campo.select(0, n);
    pedir_tudo();
    nova_consulta();
}
/// --foto --buscar termo
pub fn abrir_com(termo: &str) {
    a().texto.campo.set_text(termo, false);
    abrir();
}
pub fn fechar() {
    a().texto.aberta = false;
    a().texto.achados.clear();
    a().texto.botoes.clear();
    invalidate();
}
pub fn aberta() -> bool {
    a().texto.aberta
}
pub fn alternar() {
    if a().texto.aberta {
        fechar();
    } else {
        abrir();
    }
}
fn resultados(i: usize, consulta: &str) -> impl Iterator<Item = (usize, Pos, Pos)> {
    texto::buscar(palavras(i), consulta).into_iter().map(move |(x, y)| (i, x, y))
}
/// o resultado atual passa a ser o primeiro da página em que a busca começou para a frente
fn primeiro() {
    let inicio = a().texto.inicio;
    a().texto.atual = a().texto.achados.iter().position(|m| m.0 >= inicio).unwrap_or(0);
    mostrar();
}
fn nova_consulta() {
    a().texto.inicio = current_page();
    let consulta = a().texto.campo.string();
    a().texto.achados = (0..a().pages.len()).flat_map(|i| resultados(i, &consulta)).collect();
    primeiro();
    invalidate();
}
/// chegou o texto da página `i`: junta os resultados dela aos outros, na ordem
fn juntar(i: usize) {
    let consulta = a().texto.campo.string();
    let anterior = a().texto.achados.get(a().texto.atual).copied();
    let t = &mut a().texto;
    let de = t.achados.partition_point(|m| m.0 < i);
    let ate = t.achados.partition_point(|m| m.0 <= i);
    t.achados.splice(de..ate, resultados(i, &consulta));
    match anterior.and_then(|x| t.achados.iter().position(|&y| y == x)) {
        Some(n) => t.atual = n,
        None => primeiro(), // o primeiro resultado apareceu agora
    }
}
fn ir(passo: i32) {
    let n = a().texto.achados.len() as i32;
    if n > 0 {
        a().texto.atual = (a().texto.atual as i32 + passo).rem_euclid(n) as usize;
        mostrar();
        invalidate();
    }
}
/// rola até o resultado atual, se ele estiver fora da vista
fn mostrar() {
    let Some(&(pg, x, y)) = a().texto.achados.get(a().texto.atual) else { return };
    if page_rect(pg as i32).is_none() {
        go_page(pg as i32);
    }
    let Some(r) = page_rect(pg as i32) else { return };
    let Some(&(x0, y0, x1, y1)) = texto::marcas(palavras(pg), x, y).first() else { return };
    let z = zoom();
    let (vw, vh) = view_size();
    let (cima, baixo) = (r.top + y0 * z, r.top + y1 * z);
    let (esq, dir) = (r.left + x0 * z, r.left + x1 * z);
    if cima < a().tb + BARRA_H + 16.0 || baixo > a().tb + vh - 16.0 {
        a().sy += cima - (a().tb + vh / 3.0);
    }
    if esq < side_w() || dir > side_w() + vw {
        a().sx += esq - (side_w() + vw / 3.0);
    }
    clamp_scroll();
}
fn fazer(b: Botao) {
    match b {
        Botao::Anterior => ir(-1),
        Botao::Proximo => ir(1),
        Botao::Fechar => fechar(),
    }
}
/// clique na barra de busca: true se foi nela
pub fn clique(x: f32, y: f32, shift: bool) -> bool {
    if !a().texto.aberta || !hit(&a().texto.area, x, y) {
        return false;
    }
    if let Some(b) = a().texto.botoes.iter().find(|b| hit(&b.1, x, y)).map(|b| b.0) {
        fazer(b);
    } else {
        a().texto.campo.click(dw(), &a().tf_sub, pt(x, y), shift);
        invalidate();
    }
    true
}
/// o ponteiro certo em (x, y), ou None para o de sempre
pub fn ponteiro(x: f32, y: f32) -> Option<PCWSTR> {
    if a().texto.aberta && hit(&a().texto.area, x, y) {
        return Some(if a().texto.botoes.iter().any(|b| hit(&b.1, x, y)) { IDC_ARROW } else { IDC_IBEAM });
    }
    (a().texto.selecionando || no_texto(x, y).is_some()).then_some(IDC_IBEAM)
}
/// numa imagem a leitura começa quando o ponteiro passa por cima dela
pub fn passou(x: f32, y: f32) {
    if !a().pdf && pode() && page_at(x, y).is_some() && y > a().tb {
        pedir(0);
    }
}
/// as teclas da busca e da seleção; true = tratada
pub fn tecla(k: u16) -> bool {
    let (ctrl, shift, alt) = (app2d::key_down(VK_CONTROL.0), app2d::key_down(VK_SHIFT.0), app2d::key_down(VK_MENU.0));
    if alt {
        return false;
    }
    if ctrl && k == 0x46 {
        abrir(); // Ctrl+F
        return true;
    }
    if !a().texto.aberta {
        return match k {
            0x43 if ctrl => copiar(),
            0x41 if ctrl && !shift => {
                selecionar_tudo();
                true
            }
            _ => false,
        };
    }
    match VIRTUAL_KEY(k) {
        VK_ESCAPE => fechar(),
        VK_RETURN | VK_F3 => ir(if shift { -1 } else { 1 }),
        _ if ctrl && k == 0x47 => ir(if shift { -1 } else { 1 }), // Ctrl+G
        VK_SPACE => {}                                             // vai para o campo pelo WM_CHAR, não rola a página
        _ => {
            // Ctrl+C sem nada selecionado no campo copia o texto da página
            if ctrl && k == 0x43 && a().texto.campo.caret == a().texto.campo.anchor {
                return copiar();
            }
            let antes = a().texto.campo.text.clone();
            if !a().texto.campo.on_key(k, shift, ctrl) {
                return false;
            }
            if a().texto.campo.text != antes {
                nova_consulta();
            } else {
                invalidate();
            }
        }
    }
    true
}
pub fn letra(c: u16) {
    if !a().texto.aberta {
        return;
    }
    let antes = a().texto.campo.text.clone();
    a().texto.campo.on_char(c);
    if a().texto.campo.text != antes {
        nova_consulta();
    }
}

// ---- desenho

/// a seleção e os resultados em cima da página `i`, desenhada em `r`
pub fn marcar(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, i: usize, r: RectF, z: f32) {
    if !pode() {
        return;
    }
    let pinta = |m: (f32, f32, f32, f32), c: Cor| unsafe {
        br.SetColor(&c);
        rt.FillRectangle(&rf(r.left + m.0 * z, r.top + m.1 * z, r.left + m.2 * z, r.top + m.3 * z), br);
    };
    if let Some((de, ate)) = limites() {
        if (de.0..=ate.0).contains(&i) {
            let (x, y) = na_pagina(i, de, ate);
            for m in texto::marcas(palavras(i), x, y) {
                pinta(m, col(0.0, 0.48, 1.0, 0.30));
            }
        }
    }
    for (k, &(pg, x, y)) in a().texto.achados.iter().enumerate() {
        if pg == i {
            for m in texto::marcas(palavras(i), x, y) {
                pinta(m, if k == a().texto.atual { col(1.0, 0.58, 0.0, 0.55) } else { col(1.0, 0.85, 0.0, 0.35) });
            }
        }
    }
}
/// a barra de busca, no canto de cima à direita
pub fn pintar_barra(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, wd: f32) {
    a().texto.botoes.clear();
    if !a().texto.aberta {
        return;
    }
    let w_ = BARRA_W.min(wd - 16.0);
    let area = rf(wd - w_ - 12.0, a().tb + 8.0, wd - 12.0, a().tb + 8.0 + BARRA_H);
    a().texto.area = area;
    unsafe {
        glass(rt, br, dark, area);
        let campo = rf(area.left + 14.0, area.top + 6.0, area.right - 172.0, area.bottom - 6.0);
        let (Some(tinta), Some(sel)) = (brush(rt, c2(dark, col(1.0, 1.0, 1.0, 0.92), col(0.0, 0.0, 0.0, 0.88))), brush(rt, col(0.0, 0.48, 1.0, 0.35))) else { return };
        if a().texto.campo.is_empty() {
            br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.4), col(0.0, 0.0, 0.0, 0.4)));
            txt(rt, br, &tr("Buscar"), &a().tf_sub, rf(campo.left + 6.0, campo.top, campo.right, campo.bottom), true);
        }
        let tf = a().tf_sub.clone();
        a().texto.campo.draw(rt, dw(), &tf, campo, &tinta, &sel, &tinta, true, false);
        // "3 de 17", ou o que falta para ter um número
        let lendo = a().pages.iter().any(|p| p.lendo);
        let estado = if a().texto.campo.is_empty() {
            String::new()
        } else if !a().texto.achados.is_empty() {
            cf!(tr("%d de %d"), a().texto.atual as i32 + 1, a().texto.achados.len() as i32)
        } else if lendo {
            tr("Lendo o texto…")
        } else if a().texto.sem_leitura {
            tr("Não foi possível ler o texto.")
        } else {
            tr("Não encontrado")
        };
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.55), col(0.0, 0.0, 0.0, 0.55)));
        txt(rt, br, &estado, &a().tf_thumb, rf(area.right - 172.0, area.top, area.right - 90.0, area.bottom), true);
        let mut x = area.right - 88.0;
        for (b, g) in [(Botao::Anterior, 0xE76Bu16), (Botao::Proximo, 0xE76C), (Botao::Fechar, 0xE711)] {
            let r = rf(x, area.top + 5.0, x + 26.0, area.bottom - 5.0);
            br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.8), col(0.0, 0.0, 0.0, 0.7)));
            glyph(rt, br, g, r);
            a().texto.botoes.push((b, r));
            x += 27.0;
        }
    }
}
