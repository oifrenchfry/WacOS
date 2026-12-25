//! Marcar: desenhar as marcas, escolher, mover, redimensionar e apagar, a caixa de texto, a assinatura, o Alfa
//! Instantâneo, a seleção retangular e a conversão para anotações do PDF.

use std::collections::HashMap;
use std::rc::Rc;

use super::*;
use imagem::Img;

pub const TRACOS: [f32; 3] = [1.5, 3.0, 6.0];
pub const CORPOS: [f32; 3] = [12.0, 18.0, 32.0];
/// lado do ícone de nota
const NOTA: f32 = 18.0;

/// quanto as espessuras e letras crescem: numa foto de 4000 px um traço de 3 px sumiria
pub fn escala() -> f32 {
    if a().pdf {
        1.0
    } else {
        (a().img.w.max(a().img.h) as f32 / 1200.0).max(1.0)
    }
}

static BITMAPS: Global<Option<HashMap<usize, (Rc<Img>, ID2D1Bitmap)>>> = Global::new(None);

/// o bitmap de uma figura colada (um por figura e por alvo de desenho)
fn bitmap_da_figura(rt: &ID2D1RenderTarget, f: &Rc<Img>, na_tela: bool) -> Option<ID2D1Bitmap> {
    if !na_tela {
        return bitmap_da_imagem(rt, f);
    }
    let m = BITMAPS.get().get_or_insert_with(HashMap::new);
    let k = Rc::as_ptr(f) as usize;
    if let Some((_, b)) = m.get(&k) {
        return Some(b.clone());
    }
    let b = bitmap_da_imagem(rt, f)?;
    if m.len() > 32 {
        m.clear();
    }
    m.insert(k, (f.clone(), b.clone()));
    Some(b)
}
pub fn esquecer_bitmaps() {
    *BITMAPS.get() = None;
}

fn formato_do_texto(tam: f32) -> Option<IDWriteTextFormat> {
    let n = DWRITE_FONT_WEIGHT_NORMAL;
    cjk::format(dw(), "Helvetica", n, DWRITE_FONT_STYLE_NORMAL, tam.max(1.0), "").or_else(|| cjk::format(dw(), "Arial", n, DWRITE_FONT_STYLE_NORMAL, tam.max(1.0), ""))
}

/// largura e altura do texto nas medidas da página
pub fn medir_texto(t: &str, corpo: f32) -> (f32, f32) {
    let Some(f) = formato_do_texto(corpo) else { return (corpo, corpo) };
    unsafe {
        if let Ok(l) = dw().CreateTextLayout(&w(t), &f, 100000.0, 100000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut m).is_ok() {
                return (m.widthIncludingTrailingWhitespace.max(4.0), m.height);
            }
        }
    }
    (corpo, corpo)
}

/// desenha a marca na página `r` (zoom `z`); `final_` = indo para o arquivo ou o papel (sem enfeites de edição)
pub fn desenhar(rt: &ID2D1RenderTarget, an: &Ann, r: RectF, z: f32, final_: bool) {
    if an.pts.is_empty() {
        return;
    }
    let mut c = an.col;
    if an.tool == T_HILITE {
        c.a = 0.35;
    }
    unsafe {
        let Some(b) = brush(rt, c) else { return };
        let p = |q: Ponto| pt(r.left + q.x * z, r.top + q.y * z);
        let round = a().round.clone();
        let wd = an.w * z;
        let ultimo = *an.pts.last().unwrap();
        let (p0, p1) = (p(an.pts[0]), p(ultimo));
        let q = rf(p0.x.min(p1.x), p0.y.min(p1.y), p0.x.max(p1.x), p0.y.max(p1.y));
        match an.tool {
            T_PEN | T_HILITE | T_SIGN => {
                if let Ok(g) = d2d().CreatePathGeometry() {
                    if let Ok(s) = g.Open() {
                        s.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
                        for q in &an.pts[1..] {
                            s.AddLine(p(*q));
                        }
                        if an.pts.len() == 1 {
                            s.AddLine(p(pt(an.pts[0].x + 0.1, an.pts[0].y)));
                        }
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                        let _ = s.Close();
                        rt.DrawGeometry(&g, &b, wd, round.as_ref());
                    }
                }
            }
            T_RECT => rt.DrawRectangle(&q, &b, wd, None),
            T_OVAL => rt.DrawEllipse(&ell(pt((q.left + q.right) / 2.0, (q.top + q.bottom) / 2.0), (q.right - q.left) / 2.0, (q.bottom - q.top) / 2.0), &b, wd, None),
            T_LINE => rt.DrawLine(p0, p1, &b, wd, round.as_ref()),
            T_ARROW => {
                rt.DrawLine(p0, p1, &b, wd, round.as_ref());
                let ang = (p1.y - p0.y).atan2(p1.x - p0.x);
                let l = 11.0 * z * escala() + wd;
                for s in [0.5f32, -0.5] {
                    rt.DrawLine(p1, pt(p1.x - l * (ang + s).cos(), p1.y - l * (ang + s).sin()), &b, wd, round.as_ref());
                }
            }
            T_REDACT => {
                b.SetColor(&col(0.0, 0.0, 0.0, 1.0));
                rt.FillRectangle(&q, &b);
                if !final_ {
                    b.SetColor(&col(1.0, 0.23, 0.19, 1.0));
                    rt.DrawRectangle(&q, &b, 1.0, None);
                }
            }
            T_CROP => {
                if let Some(dim) = brush(rt, col(0.0, 0.0, 0.0, 0.40)) {
                    rt.FillRectangle(&rf(r.left, r.top, r.right, q.top), &dim);
                    rt.FillRectangle(&rf(r.left, q.bottom, r.right, r.bottom), &dim);
                    rt.FillRectangle(&rf(r.left, q.top, q.left, q.bottom), &dim);
                    rt.FillRectangle(&rf(q.right, q.top, r.right, q.bottom), &dim);
                }
                b.SetColor(&col(1.0, 1.0, 1.0, 1.0));
                rt.DrawRectangle(&q, &b, 1.5, None);
            }
            T_DEST | T_UNDER | T_STRIKE => {
                for par in an.pts.chunks_exact(2) {
                    let (x, y) = (p(par[0]), p(par[1]));
                    if an.tool == T_DEST {
                        c.a = 0.38;
                        b.SetColor(&c);
                        rt.FillRectangle(&rf(x.x, x.y, y.x, y.y), &b);
                    } else {
                        let h = if an.tool == T_UNDER { y.y } else { (x.y + y.y) / 2.0 };
                        rt.DrawLine(pt(x.x, h), pt(y.x, h), &b, (1.2 * z).max(1.0), None);
                    }
                }
            }
            T_NOTE => {
                let l = NOTA * z * escala();
                let area = rf(p0.x, p0.y, p0.x + l, p0.y + l);
                b.SetColor(&col(1.0, 0.84, 0.2, 1.0));
                rt.FillRectangle(&area, &b);
                b.SetColor(&col(0.55, 0.45, 0.0, 1.0));
                rt.DrawRectangle(&area, &b, 1.0, None);
                for k in 1..4 {
                    let y = p0.y + k as f32 * l / 4.0;
                    rt.DrawLine(pt(p0.x + l * 0.22, y), pt(p0.x + l * 0.78, y), &b, 1.0, None);
                }
            }
            T_IMAGE => {
                if let Some(bmp) = an.fig.as_ref().and_then(|f| bitmap_da_figura(rt, f, !final_)) {
                    rt.DrawBitmap(&bmp, Some(&q), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
            }
            T_TEXT => {
                if let Some(f) = formato_do_texto(an.size * z) {
                    rt.DrawText(&w(&an.text), &f, &rf(p0.x, p0.y, p0.x + 20000.0, p0.y + 20000.0), &b, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                }
            }
            _ => {}
        }
    }
}

/// o retângulo que a marca ocupa (medidas da página)
pub fn caixa(an: &Ann) -> (f32, f32, f32, f32) {
    let mut c = an.pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |c, q| (c.0.min(q.x), c.1.min(q.y), c.2.max(q.x), c.3.max(q.y)));
    match an.tool {
        T_TEXT => {
            let (w, h) = medir_texto(&an.text, an.size);
            c.2 = c.0 + w;
            c.3 = c.1 + h;
        }
        T_NOTE => {
            c.2 = c.0 + NOTA * escala();
            c.3 = c.1 + NOTA * escala();
        }
        _ => {}
    }
    c
}

fn ate_segmento(p: Ponto, a_: Ponto, b: Ponto) -> f32 {
    let (dx, dy) = (b.x - a_.x, b.y - a_.y);
    let t = (((p.x - a_.x) * dx + (p.y - a_.y) * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    (p.x - a_.x - t * dx).hypot(p.y - a_.y - t * dy)
}

/// a marca de cima que está em `q` da página
pub fn em(page: i32, q: Ponto) -> Option<usize> {
    let folga = 5.0 / zoom();
    a().anns.iter().enumerate().rev().find(|(_, an)| {
        if an.page != page || an.pts.is_empty() {
            return false;
        }
        let c = caixa(an);
        let dentro = q.x >= c.0 - folga && q.x <= c.2 + folga && q.y >= c.1 - folga && q.y <= c.3 + folga;
        match an.tool {
            T_PEN | T_HILITE | T_SIGN | T_LINE | T_ARROW => {
                let d = folga + an.w / 2.0;
                an.pts.windows(2).any(|s| ate_segmento(q, s[0], s[1]) <= d) || (an.pts.len() == 1 && dentro)
            }
            T_DEST | T_UNDER | T_STRIKE => an.pts.chunks_exact(2).any(|p| q.x >= p[0].x && q.x <= p[1].x && q.y >= p[0].y - folga && q.y <= p[1].y + folga),
            // só a borda: dá para desenhar dentro de um retângulo grande
            T_RECT | T_OVAL => {
                let borda = folga + an.w;
                dentro && ((q.x - c.0).abs() <= borda || (q.x - c.2).abs() <= borda || (q.y - c.1).abs() <= borda || (q.y - c.3).abs() <= borda || (an.tool == T_OVAL && ((((q.x - (c.0 + c.2) / 2.0) / ((c.2 - c.0) / 2.0).max(1.0)).powi(2) + ((q.y - (c.1 + c.3) / 2.0) / ((c.3 - c.1) / 2.0).max(1.0)).powi(2)).sqrt() - 1.0).abs() < 0.15))
            }
            T_CROP => false,
            _ => dentro,
        }
    })
    .map(|x| x.0)
}

/// as alças da marca escolhida (medidas da página)
fn alcas(an: &Ann) -> Vec<Ponto> {
    match an.tool {
        T_LINE | T_ARROW => vec![an.pts[0], *an.pts.last().unwrap()],
        T_RECT | T_OVAL | T_IMAGE | T_REDACT => {
            let c = caixa(an);
            vec![pt(c.0, c.1), pt(c.2, c.1), pt(c.0, c.3), pt(c.2, c.3)]
        }
        _ => Vec::new(),
    }
}

/// o contorno e as alças da escolhida
pub fn desenhar_escolha(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, page: i32, r: RectF, z: f32) {
    let Some(an) = a().sel.and_then(|i| a().anns.get(i)).filter(|an| an.page == page && !an.pts.is_empty()) else { return };
    let c = caixa(an);
    unsafe {
        br.SetColor(&col(0.0, 0.48, 1.0, 0.9));
        let alc = alcas(an);
        if alc.is_empty() {
            rt.DrawRectangle(&rf(r.left + c.0 * z - 3.0, r.top + c.1 * z - 3.0, r.left + c.2 * z + 3.0, r.top + c.3 * z + 3.0), br, 1.0, None);
        }
        for q in alc {
            let ce = pt(r.left + q.x * z, r.top + q.y * z);
            br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
            rt.FillEllipse(&ell(ce, 5.0, 5.0), br);
            br.SetColor(&col(0.0, 0.48, 1.0, 1.0));
            rt.DrawEllipse(&ell(ce, 5.0, 5.0), br, 1.5, None);
        }
    }
}

/// o Alfa Instantâneo por cima da imagem (vermelho translúcido no que seria apagado)
pub fn desenhar_mascara(rt: &ID2D1RenderTarget, r: RectF) {
    let Some(m) = a().mascara.as_ref() else { return };
    if let Some(b) = &m.bmp {
        unsafe {
            rt.DrawBitmap(b, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
    }
}

fn pintar_mascara(m: Vec<bool>, semente: (i32, i32), tol: i32, de: Ponto) -> Mascara {
    let (w, h) = (a().img.w, a().img.h);
    let mut px = vec![0u8; m.len() * 4];
    for (p, &sim) in px.chunks_exact_mut(4).zip(&m) {
        if sim {
            p.copy_from_slice(&[24, 30, 128, 128]);
        }
    }
    let bmp = a().rt.clone().and_then(|rt| bitmap_da_imagem(&rt, &Img { w, h, px }));
    Mascara { m, semente, tol, de, bmp }
}

// ------------------------------------------------------------------ mouse

#[derive(Clone, Copy)]
pub enum Arrasto {
    Mover,
    Alca(usize),
}

pub struct Movendo {
    pub como: Arrasto,
    pub de: Ponto,
    pub original: Ann,
    pub mudou: bool,
}

fn desenho_livre(t: i32) -> bool {
    matches!(t, T_PEN | T_HILITE | T_SIGN)
}

fn nova_marca(page: i32, tool: i32, pts: Vec<Ponto>) -> Ann {
    let cor = if tool == T_SIGN {
        COLORS[0]
    } else if matches!(tool, T_HILITE | T_NOTE | T_DEST) && (a().color == 0 || !a().cor_escolhida) {
        COLORS[3]
    } else {
        COLORS[a().color]
    };
    let k = escala();
    let w = match tool {
        T_HILITE => 16.0 * k,
        T_SIGN => 2.2 * k,
        _ => TRACOS[a().traco] * k,
    };
    Ann { page, tool, col: cor, pts, text: String::new(), w, size: CORPOS[a().corpo] * k, fig: None }
}

pub fn acrescentar(an: Ann) {
    doc::lembrar();
    a().anns.push(an);
    a().sel = None;
    invalidate();
}

/// botão apertado sobre a área das páginas com a barra Marcar aberta
pub fn apertou(x: f32, y: f32) {
    commit_text();
    let Some((pg, at)) = page_at(x, y) else {
        a().sel = None;
        invalidate();
        return;
    };
    let tool = a().tool;
    // uma alça da escolhida
    if let Some(i) = a().sel.filter(|&i| a().anns.get(i).is_some_and(|an| an.page == pg)) {
        let raio = 8.0 / zoom();
        if let Some(k) = alcas(&a().anns[i]).iter().position(|q| (q.x - at.x).hypot(q.y - at.y) <= raio) {
            a().movendo = Some(Movendo { como: Arrasto::Alca(k), de: at, original: a().anns[i].clone(), mudou: false });
            return;
        }
    }
    // clicar numa marca já feita escolhe (menos com as canetas e as ferramentas de pixels, que desenham por cima)
    if !desenho_livre(tool) && !matches!(tool, T_WAND | T_CROP) {
        if let Some(i) = em(pg, at) {
            a().sel = Some(i);
            a().movendo = Some(Movendo { como: Arrasto::Mover, de: at, original: a().anns[i].clone(), mudou: false });
            invalidate();
            return;
        }
    }
    a().sel = None;
    match tool {
        T_TEXT | T_NOTE => {
            abrir_texto(pg, at, None);
            return;
        }
        T_SIGN if !a().sign.is_empty() && !a().sign_capture => {
            // põe a assinatura guardada (180 unidades de largura)
            let sw = 180.0 * if a().pdf { 1.0 } else { (a().pages[pg as usize].w / 900.0).max(1.0) };
            doc::lembrar();
            for s_ in a().sign.clone() {
                let pts = s_.iter().map(|q| pt(at.x + q.x * sw, at.y + q.y * sw - sw * 0.15)).collect();
                let an = nova_marca(pg, T_SIGN, pts);
                a().anns.push(an);
            }
            invalidate();
            return;
        }
        T_WAND => {
            if !a().pdf {
                let (sx, sy) = (at.x as i32, at.y as i32);
                let m = imagem::varinha(&a().img, sx, sy, 24);
                a().selecao = None;
                a().mascara = Some(pintar_mascara(m, (sx, sy), 24, pt(x, y)));
                a().varinha_ativa = true;
                invalidate();
            }
            return;
        }
        T_CROP => {
            a().mascara = None;
            a().sel_pg = pg;
            a().selecao = Some((at, at));
            a().selecionando_area = true;
            invalidate();
            return;
        }
        T_SIGN if !a().sign_capture => {
            a().sign_capture = true;
            doc::lembrar();
            a().sign_from = a().anns.len();
        }
        _ => {}
    }
    let mut pts = vec![at];
    if !desenho_livre(tool) {
        pts.push(at);
    }
    a().cur = nova_marca(pg, tool, pts);
    a().drawing = true;
}

/// o ponto da janela preso dentro da página `pg`
fn na_pagina(pg: i32, x: f32, y: f32) -> Option<Ponto> {
    let r = page_rect(pg)?;
    let z = zoom();
    let p = a().pages.get(pg as usize)?;
    Some(pt(((x - r.left) / z).clamp(0.0, p.w), ((y - r.top) / z).clamp(0.0, p.h)))
}

/// true se o arrasto era de uma marca
pub fn arrastou(x: f32, y: f32) -> bool {
    if a().drawing {
        let pg = a().cur.page;
        if let Some(mut q) = na_pagina(pg, x, y) {
            let shift = app2d::key_down(VK_SHIFT.0);
            let c = &mut a().cur;
            if desenho_livre(c.tool) {
                c.pts.push(q);
            } else {
                let p0 = c.pts[0];
                if shift && matches!(c.tool, T_RECT | T_OVAL) {
                    // quadrado e círculo com Shift
                    let l = (q.x - p0.x).abs().max((q.y - p0.y).abs());
                    q = pt(p0.x + l.copysign(q.x - p0.x), p0.y + l.copysign(q.y - p0.y));
                } else if shift && matches!(c.tool, T_LINE | T_ARROW) {
                    // linhas em passos de 45 graus
                    let (dx, dy) = (q.x - p0.x, q.y - p0.y);
                    let ang = (dy.atan2(dx) / std::f32::consts::FRAC_PI_4).round() * std::f32::consts::FRAC_PI_4;
                    let l = dx.hypot(dy);
                    q = pt(p0.x + l * ang.cos(), p0.y + l * ang.sin());
                }
                *c.pts.last_mut().unwrap() = q;
            }
        }
        invalidate();
        return true;
    }
    if a().movendo.is_some() {
        let Some(i) = a().sel.filter(|&i| i < a().anns.len()) else {
            a().movendo = None;
            return true;
        };
        let pg = a().anns[i].page;
        let Some(q) = page_rect(pg).map(|r| pt((x - r.left) / zoom(), (y - r.top) / zoom())) else { return true };
        let m = a().movendo.as_ref().unwrap();
        let (dx, dy) = (q.x - m.de.x, q.y - m.de.y);
        if !m.mudou && (dx.hypot(dy)) * zoom() < 3.0 {
            return true;
        }
        if !m.mudou {
            doc::lembrar();
            a().movendo.as_mut().unwrap().mudou = true;
        }
        let m = a().movendo.as_ref().unwrap();
        let mut n = m.original.clone();
        match m.como {
            // marcas de texto ficam onde o texto está
            Arrasto::Mover if !matches!(n.tool, T_DEST | T_UNDER | T_STRIKE) => n.pts.iter_mut().for_each(|p| {
                p.x += dx;
                p.y += dy;
            }),
            Arrasto::Mover => {}
            Arrasto::Alca(k) => {
                if matches!(n.tool, T_LINE | T_ARROW) {
                    let j = if k == 0 { 0 } else { n.pts.len() - 1 };
                    n.pts[j] = q;
                } else {
                    let c = caixa(&n);
                    // o canto oposto fica parado
                    let fixo = pt(if k % 2 == 0 { c.2 } else { c.0 }, if k < 2 { c.3 } else { c.1 });
                    let mut q = q;
                    if n.tool == T_IMAGE && !app2d::key_down(VK_SHIFT.0) {
                        // a figura mantém a proporção (Shift solta)
                        let razao = (c.2 - c.0) / (c.3 - c.1).max(1e-3);
                        let h = ((q.x - fixo.x).abs() / razao.max(1e-3)).max(1.0);
                        q.y = fixo.y + h.copysign(q.y - fixo.y);
                    }
                    n.pts = vec![pt(fixo.x.min(q.x), fixo.y.min(q.y)), pt(fixo.x.max(q.x), fixo.y.max(q.y))];
                }
            }
        }
        a().anns[i] = n;
        invalidate();
        return true;
    }
    if a().varinha_ativa {
        let Some(m) = a().mascara.as_ref() else { return true };
        // arrastar para longe aumenta a tolerância, como no Mac
        let tol = (24.0 + (x - m.de.x).hypot(y - m.de.y) / 2.0).min(250.0) as i32;
        if (tol - m.tol).abs() >= 3 {
            let (s, de) = (m.semente, m.de);
            let nova = imagem::varinha(&a().img, s.0, s.1, tol);
            a().mascara = Some(pintar_mascara(nova, s, tol, de));
            invalidate();
        }
        return true;
    }
    if a().selecionando_area {
        let pg = a().sel_pg;
        if let (Some((p0, _)), Some(q)) = (a().selecao, na_pagina(pg, x, y)) {
            a().selecao = Some((p0, q));
            invalidate();
        }
        return true;
    }
    false
}

pub fn soltou() {
    a().movendo = None;
    a().varinha_ativa = false;
    if a().selecionando_area {
        a().selecionando_area = false;
        if a().selecao.is_some_and(|(p, q)| (p.x - q.x).abs() * zoom() < 4.0 || (p.y - q.y).abs() * zoom() < 4.0) {
            a().selecao = None;
        }
        invalidate();
    }
    if !a().drawing {
        return;
    }
    a().drawing = false;
    let c = std::mem::take(&mut a().cur);
    let (p0, p1) = (c.pts[0], *c.pts.last().unwrap());
    let minusculo = !desenho_livre(c.tool) && (p0.x - p1.x).hypot(p0.y - p1.y) * zoom() < 4.0;
    if minusculo {
        invalidate();
        return;
    }
    if c.tool == T_SIGN {
        // o passo do desfazer foi guardado no primeiro traço da assinatura
        a().anns.push(c);
    } else {
        let livre = desenho_livre(c.tool);
        acrescentar(c);
        // a forma recém-feita fica escolhida, para mover ou ajustar
        if !livre {
            a().sel = Some(a().anns.len() - 1);
        }
    }
    invalidate();
}

/// duplo clique num texto ou nota: editar
pub fn duplo(x: f32, y: f32) -> bool {
    let Some((pg, at)) = page_at(x, y) else { return false };
    let Some(i) = em(pg, at).filter(|&i| matches!(a().anns[i].tool, T_TEXT | T_NOTE)) else { return false };
    a().movendo = None;
    let at = a().anns[i].pts[0];
    abrir_texto(pg, at, Some(i));
    true
}

pub fn apagar_escolhida() -> bool {
    let Some(i) = a().sel.filter(|&i| i < a().anns.len()) else { return false };
    doc::lembrar();
    a().anns.remove(i);
    a().sel = None;
    invalidate();
    true
}

/// a cor, a espessura ou a letra novas valem também para a escolhida
pub fn mudar_escolhida(f: impl FnOnce(&mut Ann)) {
    if let Some(i) = a().sel.filter(|&i| i < a().anns.len()) {
        doc::lembrar();
        f(&mut a().anns[i]);
        invalidate();
    }
}

/// Destacar, sublinhar ou riscar o texto selecionado
pub fn destacar(tool: i32) -> bool {
    let trechos = busca::retangulos_da_selecao();
    if trechos.is_empty() {
        return false;
    }
    doc::lembrar();
    for (pg, rects) in trechos {
        let pts = rects.iter().flat_map(|m| [pt(m.0, m.1), pt(m.2, m.3)]).collect();
        let an = nova_marca(pg as i32, tool, pts);
        a().anns.push(an);
    }
    busca::limpar_selecao();
    invalidate();
    true
}

/// uma imagem colada como objeto, no meio do que está à vista
pub fn colar_figura(img: Img) {
    if a().pages.is_empty() {
        return;
    }
    let (vw, vh) = view_size();
    let pg = current_page() as i32;
    let Some(r) = page_rect(pg) else { return };
    let z = zoom();
    let (pw, ph) = (a().pages[pg as usize].w, a().pages[pg as usize].h);
    let k = (pw * 0.6 / img.w as f32).min(ph * 0.6 / img.h as f32).min(1.0);
    let (w, h) = (img.w as f32 * k, img.h as f32 * k);
    let cx = ((side_w() + vw / 2.0 - r.left) / z).clamp(w / 2.0, (pw - w / 2.0).max(w / 2.0));
    let cy = ((a().tb + vh / 2.0 - r.top) / z).clamp(h / 2.0, (ph - h / 2.0).max(h / 2.0));
    let mut an = nova_marca(pg, T_IMAGE, vec![pt(cx - w / 2.0, cy - h / 2.0), pt(cx + w / 2.0, cy + h / 2.0)]);
    an.fig = Some(Rc::new(img));
    set_markup(true);
    a().tool = T_RECT;
    acrescentar(an);
    a().sel = Some(a().anns.len() - 1);
}

// ------------------------------------------------------------------ caixa de texto

/// Ctrl+S, Ctrl+P, Ctrl+W e Ctrl+Shift+A valem mesmo digitando: a caixa grava e a janela faz o resto
pub fn atalho_da_janela(k: u16) -> bool {
    let (ctrl, shift, alt) = (app2d::key_down(VK_CONTROL.0), app2d::key_down(VK_SHIFT.0), app2d::key_down(VK_MENU.0));
    ctrl && !alt && (matches!(k, 0x53 | 0x50 | 0x57) || shift && k == 0x41)
}

extern "system" fn text_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_KEYDOWN && (w_.0 as u16 == VK_RETURN.0 && !app2d::key_down(VK_SHIFT.0) || w_.0 as u16 == VK_ESCAPE.0) {
            if w_.0 as u16 == VK_ESCAPE.0 {
                a().texto_cancelado = true;
            }
            commit_text();
            return LRESULT(0);
        }
        if m == WM_KEYDOWN && atalho_da_janela(w_.0 as u16) {
            commit_text();
            let _ = PostMessageW(a().hwnd, WM_KEYDOWN, w_, l);
            return LRESULT(0);
        }
        if m == WM_CHAR && (w_.0 == 13 && !app2d::key_down(VK_SHIFT.0) || w_.0 == 27) {
            return LRESULT(0);
        }
        if m == WM_KILLFOCUS {
            let _ = PostMessageW(a().hwnd, WM_PV_TEXTO, WPARAM(0), LPARAM(0));
        }
        let old: WNDPROC = std::mem::transmute(a().text_old);
        CallWindowProcW(old, h, m, w_, l)
    }
}

pub fn commit_text() {
    let h = a().text;
    if h.0.is_null() {
        return;
    }
    let t = unsafe {
        let n = GetWindowTextLengthW(h);
        let mut b = vec![0u16; n as usize + 1];
        let k = GetWindowTextW(h, &mut b);
        from_w(&b[..k as usize])
    }
    .replace("\r\n", "\n");
    a().text = HWND::default();
    unsafe {
        let _ = DestroyWindow(h);
    }
    let editada = a().text_edit.take();
    if std::mem::take(&mut a().texto_cancelado) {
        invalidate();
        return;
    }
    match editada {
        Some(i) if i < a().anns.len() => {
            if a().anns[i].text != t {
                doc::lembrar();
                if t.is_empty() {
                    a().anns.remove(i);
                    a().sel = None;
                } else {
                    a().anns[i].text = t;
                }
            }
        }
        _ if !t.is_empty() && a().text_page >= 0 => {
            let tool = if a().tool == T_NOTE { T_NOTE } else { T_TEXT };
            let mut an = nova_marca(a().text_page, tool, vec![a().text_at]);
            an.text = t;
            acrescentar(an);
        }
        _ => {}
    }
    invalidate();
}

fn abrir_texto(page: i32, at: Ponto, editar: Option<usize>) {
    commit_text();
    a().text_page = page;
    a().text_at = at;
    a().text_edit = editar;
    let an = editar.and_then(|i| a().anns.get(i).cloned());
    let nota = an.as_ref().map(|x| x.tool == T_NOTE).unwrap_or(a().tool == T_NOTE);
    let (s, z) = (sc(), zoom());
    let Some(r) = page_rect(page) else { return };
    let (x, y) = (r.left + at.x * z, r.top + at.y * z);
    let corpo = an.as_ref().map(|x| x.size).unwrap_or(CORPOS[a().corpo] * escala());
    let letra = if nota { 13.0 } else { (corpo * z).clamp(9.0, 96.0) };
    let inicial = an.map(|x| x.text.replace('\n', "\r\n")).unwrap_or_default();
    let (vw, vh) = view_size();
    let (lw, lh) = if nota { (240.0, 96.0) } else { (320.0f32.max(letra * 10.0), (letra * 1.5 + 6.0).max(if inicial.contains('\n') { letra * 6.0 } else { 0.0 })) };
    let x = x.min(side_w() + vw - lw).max(side_w());
    let y = (if nota { y } else { y - 2.0 }).min(a().tb + vh - lh).max(a().tb);
    unsafe {
        if !a().text_font.is_invalid() {
            let _ = DeleteObject(a().text_font);
        }
        a().text_font = CreateFontW(-((letra * s).round() as i32), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, w!("Arial"));
        let hi: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let t = wz(&inicial);
        let Ok(e) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            pc(&t),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_AUTOHSCROLL) as u32),
            (x * s) as i32,
            (y * s) as i32,
            (lw * s) as i32,
            (lh * s) as i32,
            a().hwnd,
            None,
            hi,
            None,
        ) else {
            return;
        };
        SendMessageW(e, WM_SETFONT, WPARAM(a().text_font.0 as usize), LPARAM(1));
        a().text_old = SetWindowLongPtrW(e, GWLP_WNDPROC, text_proc as *const () as isize);
        a().text = e;
        let n = GetWindowTextLengthW(e);
        SendMessageW(e, 0x00B1, WPARAM(n as usize), LPARAM(n as isize)); // EM_SETSEL: cursor no fim
        let _ = SetFocus(e);
    }
}

// ------------------------------------------------------------------ assinatura

/// assinatura guardada: traços normalizados (0..1 na largura do conjunto)
pub fn load_sign() {
    a().sign = app2d::read_lines(&data_path("assinatura.txt"))
        .iter()
        .map(|l| {
            l.split_whitespace()
                .filter_map(|t| {
                    let (x, y) = t.split_once(',')?;
                    Some(pt(x.parse().ok()?, y.parse().ok()?))
                })
                .collect::<Vec<_>>()
        })
        .filter(|s| !s.is_empty())
        .collect();
}
fn save_sign(strokes: &[Vec<Ponto>]) {
    let (mut x0, mut y0, mut x1) = (1e9f32, 1e9f32, -1e9f32);
    for p in strokes.iter().flatten() {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
    }
    let wd = (x1 - x0).max(1.0);
    let norm: Vec<Vec<Ponto>> = strokes.iter().map(|s| s.iter().map(|p| pt((p.x - x0) / wd, (p.y - y0) / wd)).collect()).collect();
    let linhas: Vec<String> = norm.iter().map(|s| s.iter().map(|q| format!("{:.4},{:.4} ", q.x, q.y)).collect()).collect();
    app2d::write_lines(&data_path("assinatura.txt"), &linhas);
    a().sign = norm;
}
pub fn end_sign_capture() {
    if !a().sign_capture {
        return;
    }
    a().sign_capture = false;
    let strokes: Vec<Vec<Ponto>> = a().anns.get(a().sign_from..).unwrap_or(&[]).iter().filter(|x| x.tool == T_SIGN).map(|x| x.pts.clone()).collect();
    if !strokes.is_empty() {
        save_sign(&strokes);
    }
}

// ------------------------------------------------------------------ para o arquivo

/// pinta de preto na própria imagem (nada fica por baixo)
pub fn tarja(img: &mut Img, p0: Ponto, p1: Ponto, k: f32) {
    let (w, h) = (img.w as i32, img.h as i32);
    let x0 = ((p0.x.min(p1.x) * k).floor() as i32).clamp(0, w);
    let x1 = ((p0.x.max(p1.x) * k).ceil() as i32).clamp(0, w);
    let y0 = ((p0.y.min(p1.y) * k).floor() as i32).clamp(0, h);
    let y1 = ((p0.y.max(p1.y) * k).ceil() as i32).clamp(0, h);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = (y * w + x) as usize * 4;
            img.px[i..i + 4].copy_from_slice(&[0, 0, 0, 255]);
        }
    }
}

pub fn agora_pdf() -> String {
    let t = comum::util::agora_local();
    format!("D:{:04}{:02}{:02}{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// o texto desenhado como figura: para letras que a Helvetica do PDF não tem (japonês, árabe, emoji...)
fn texto_como_figura(an: &Ann) -> Option<(pdfx::Figura, f32, f32)> {
    let (w, h) = medir_texto(&an.text, an.size);
    let k = 3.0f32.min(2000.0 / w.max(h).max(1.0));
    let (pw, ph) = (((w * k).ceil() as u32).max(1), ((h * k).ceil() as u32).max(1));
    unsafe {
        let wb = a().wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let rt: ID2D1RenderTarget = d2d().CreateWicBitmapRenderTarget(&wb, &props).ok()?.cast().ok()?;
        rt.BeginDraw();
        rt.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
        let mut m = an.clone();
        m.pts = vec![pt(0.0, 0.0)];
        desenhar(&rt, &m, rf(0.0, 0.0, pw as f32, ph as f32), k, true);
        rt.EndDraw(None, None).ok()?;
        let mut px = vec![0u8; (pw * ph * 4) as usize];
        wb.CopyPixels(std::ptr::null(), pw * 4, &mut px).ok()?;
        Some((pdfx::Figura { w: pw, h: ph, bgra: px }, pw as f32 / k, ph as f32 / k))
    }
}

/// as marcas como anotações do PDF (as tarjas e a seleção ficam de fora)
pub fn para_pdf(anns: &[Ann]) -> Vec<pdfx::Marca> {
    use pdfx::Especie;
    anns.iter()
        .filter_map(|an| {
            let p = a().pages.get(an.page as usize)?;
            let especie = match an.tool {
                T_PEN | T_SIGN => Especie::Tinta,
                T_HILITE => Especie::MarcaTexto,
                T_RECT => Especie::Retangulo,
                T_OVAL => Especie::Oval,
                T_ARROW => Especie::Seta,
                T_LINE => Especie::Linha,
                T_TEXT => Especie::Texto,
                T_DEST => Especie::Destaque,
                T_UNDER => Especie::Sublinhado,
                T_STRIKE => Especie::Riscado,
                T_NOTE => Especie::Nota,
                T_IMAGE => Especie::Figura,
                _ => return None,
            };
            let mut m = pdfx::Marca {
                pagina: an.page as usize,
                especie,
                cor: [an.col.r, an.col.g, an.col.b],
                pontos: an.pts.iter().map(|q| (q.x, q.y)).collect(),
                vista: (p.w, p.h),
                traco: an.w,
                corpo: an.size,
                texto: an.text.clone(),
                figura: an.fig.as_ref().map(|f| Rc::new(pdfx::Figura { w: f.w, h: f.h, bgra: f.px.clone() })),
            };
            if an.tool == T_TEXT && an.text.chars().any(|c| c != '\n' && pdfx::winansi(c).is_none()) {
                let (f, w, h) = texto_como_figura(an)?;
                let q = m.pontos[0];
                m.especie = Especie::Figura;
                m.pontos = vec![q, (q.0 + w, q.1 + h)];
                m.figura = Some(Rc::new(f));
            }
            Some(m)
        })
        .collect()
}
