//! O que se vê: as páginas, a marcação por cima, a barra de ferramentas, a barra Marcar, o painel Texto Detectado e
//! a lupa.

use super::*;

pub fn txt(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, s: &str, tf: &IDWriteTextFormat, r: RectF, clip: bool) {
    unsafe { rt.DrawText(&w(s), tf, &r, br, if clip { D2D1_DRAW_TEXT_OPTIONS_CLIP } else { D2D1_DRAW_TEXT_OPTIONS_NONE }, DWRITE_MEASURING_MODE_NATURAL) }
}
/// um texto com quebra de linha (o formato já quebra), cortado no retângulo
pub fn txt_quebrado(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, s: &str, tf: &IDWriteTextFormat, r: RectF) {
    txt(rt, br, s, tf, r, true);
}
pub fn altura_do_texto(s: &str, tf: &IDWriteTextFormat, larg: f32) -> f32 {
    unsafe {
        if let Ok(l) = dw().CreateTextLayout(&w(s), tf, larg.max(10.0), 20000.0) {
            let mut m = DWRITE_TEXT_METRICS::default();
            if l.GetMetrics(&mut m).is_ok() {
                return m.height;
            }
        }
    }
    16.0
}
pub fn glyph(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, g: u16, r: RectF) {
    // o SF Symbol do macOS quando a SF Pro está no PC; senão o glifo da Segoe
    unsafe {
        if comum::simbolo::segoe(rt, g, ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0), a().tf_icon.GetFontSize(), &br.cast().unwrap()) {
            return;
        }
    }
    unsafe { rt.DrawText(&[g], &a().tf_icon, &r, br, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL) }
}
pub fn c2(dark: bool, d: Cor, l: Cor) -> Cor {
    if dark {
        d
    } else {
        l
    }
}
pub unsafe fn glass(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, r: RectF) {
    let rad = (r.bottom - r.top) / 2.0;
    for k in (1..=3).rev() {
        let k = k as f32;
        br.SetColor(&col(0.0, 0.0, 0.0, if dark { 0.10 } else { 0.035 }));
        rt.FillRoundedRectangle(&rr(rf(r.left - k * 0.5, r.top + k * 0.6, r.right + k * 0.5, r.bottom + k * 1.1), rad + k, rad + k), br);
    }
    br.SetColor(&c2(dark, col(0.24, 0.24, 0.245, 1.0), col(0.985, 0.985, 0.985, 1.0)));
    rt.FillRoundedRectangle(&rr(r, rad, rad), br);
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.13), col(0.0, 0.0, 0.0, 0.09)));
    rt.DrawRoundedRectangle(&rr(rf(r.left + 0.25, r.top + 0.25, r.right - 0.25, r.bottom - 0.25), rad - 0.25, rad - 0.25), br, 0.5, None);
}
/// o fundo de um painel por cima do documento
pub unsafe fn cartao(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, area: RectF) {
    for k in (1..=3).rev() {
        let k = k as f32;
        br.SetColor(&col(0.0, 0.0, 0.0, if dark { 0.07 } else { 0.035 }));
        rt.FillRoundedRectangle(&rr(rf(area.left - k, area.top + k, area.right + k, area.bottom + k * 1.4), 13.0 + k, 13.0 + k), br);
    }
    br.SetColor(&c2(dark, col(0.19, 0.19, 0.20, 1.0), col(0.97, 0.97, 0.97, 1.0)));
    rt.FillRoundedRectangle(&rr(area, 13.0, 13.0), br);
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.10), col(0.0, 0.0, 0.0, 0.10)));
    rt.DrawRoundedRectangle(&rr(rf(area.left + 0.5, area.top + 0.5, area.right - 0.5, area.bottom - 0.5), 13.0, 13.0), br, 1.0, None);
}

/// uma pílula com uma frase, centrada em `cx`
unsafe fn pilula(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, cx: f32, y: f32, s: &str) {
    let w_ = app2d::text_w(&a().tf_thumb, s) + 28.0;
    let r = rf(cx - w_ / 2.0, y, cx + w_ / 2.0, y + 24.0);
    br.SetColor(&col(0.0, 0.0, 0.0, 0.66));
    rt.FillRoundedRectangle(&rr(r, 12.0, 12.0), br);
    br.SetColor(&col(1.0, 1.0, 1.0, 0.95));
    txt(rt, br, s, &a().tf_thumb, r, false);
}

// ------------------------------------------------------------------ barra Marcar

/// os ícones que a Segoe não tem, ou tem diferentes
unsafe fn icone(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, qual: i32, r: RectF) {
    let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
    let linha = |x0: f32, y0: f32, x1: f32, y1: f32, e: f32| rt.DrawLine(pt(cx + x0, cy + y0), pt(cx + x1, cy + y1), br, e, None);
    match qual {
        // linha
        T_LINE => linha(-7.0, 7.0, 7.0, -7.0, 1.6),
        // tarja
        T_REDACT => {
            rt.FillRectangle(&rf(cx - 8.0, cy - 4.0, cx + 8.0, cy + 4.0), br);
        }
        // varinha
        T_WAND => {
            linha(-7.0, 7.0, 2.0, -2.0, 2.0);
            for (x, y) in [(5.0, -6.0), (7.0, 1.0), (-2.0, -7.0)] {
                linha(x - 2.0, y, x + 2.0, y, 1.1);
                linha(x, y - 2.0, x, y + 2.0, 1.1);
            }
        }
        // espessura
        -1 => {
            linha(-8.0, -6.0, 8.0, -6.0, 1.0);
            linha(-8.0, -1.0, 8.0, -1.0, 2.5);
            linha(-8.0, 6.0, 8.0, 6.0, 4.5);
        }
        // remover fundo
        -2 => {
            for k in 0..6 {
                let x = -8.0 + k as f32 * 3.0;
                linha(x, -8.0, x + 1.5, -8.0, 1.0);
                linha(x, 8.0, x + 1.5, 8.0, 1.0);
                linha(-8.0, x, -8.0, x + 1.5, 1.0);
                linha(8.0, x, 8.0, x + 1.5, 1.0);
            }
            rt.FillEllipse(&ell(pt(cx, cy - 2.5), 2.8, 2.8), br);
            rt.FillRoundedRectangle(&rr(rf(cx - 4.5, cy + 1.5, cx + 4.5, cy + 6.0), 2.5, 2.5), br);
        }
        // ajustar tamanho
        -3 => {
            linha(-7.0, 7.0, 7.0, -7.0, 1.4);
            linha(2.0, -7.0, 7.0, -7.0, 1.4);
            linha(7.0, -7.0, 7.0, -2.0, 1.4);
            linha(-7.0, 2.0, -7.0, 7.0, 1.4);
            linha(-7.0, 7.0, -2.0, 7.0, 1.4);
        }
        // ajustar cor
        -4 => {
            rt.DrawEllipse(&ell(pt(cx, cy), 8.0, 8.0), br, 1.4, None);
            for y in -7..=7 {
                let m = (64.0 - (y * y) as f32).max(0.0).sqrt();
                linha(0.0, y as f32, m, y as f32, 1.0);
            }
        }
        _ => {}
    }
}

unsafe fn barra_marcar(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, wd: f32) {
    a().mbtns.clear();
    if !a().markup {
        return;
    }
    let pdf = a().pdf;
    let meio = TOOLH + MB / 2.0;
    br.SetColor(&c2(dark, col(0.21, 0.21, 0.22, 1.0), col(0.93, 0.93, 0.94, 1.0)));
    rt.FillRectangle(&rf(0.0, TOOLH, wd, TOOLH + MB), br);
    br.SetColor(&c2(dark, col(0.0, 0.0, 0.0, 0.6), col(0.0, 0.0, 0.0, 0.12)));
    rt.DrawLine(pt(0.0, TOOLH + MB - 0.5), pt(wd, TOOLH + MB - 0.5), br, 1.0, None);
    let mut tools: Vec<i32> = vec![T_PEN, T_HILITE, T_LINE, T_ARROW, T_RECT, T_OVAL, T_TEXT, T_SIGN, T_REDACT, T_CROP];
    if pdf {
        tools.insert(7, T_NOTE);
    } else {
        tools.insert(9, T_WAND);
    }
    let extras: &[(i32, i32)] = if pdf { &[] } else { &[(-2, C_FUNDO), (-4, C_COR), (-3, C_TAMANHO)] };
    // o passo dos botões encolhe nas janelas estreitas
    let vagas = tools.len() as f32 + extras.len() as f32 + 4.0 + COLORS.len() as f32 * 0.75;
    let passo = ((wd - 130.0) / vagas).clamp(20.0, 34.0);
    let meia = (passo / 2.0).min(15.0);
    let tinta = |al: f32| c2(dark, col(1.0, 1.0, 1.0, al), col(0.0, 0.0, 0.0, al - 0.08));
    let mut x = 10.0;
    let caixa = |x: f32| rf(x + passo / 2.0 - meia, meio - 14.0, x + passo / 2.0 + meia, meio + 14.0);
    let realce = |r: RectF| {
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.18), col(0.0, 0.0, 0.0, 0.10)));
        rt.FillRoundedRectangle(&rr(r, 6.0, 6.0), br);
    };
    for t in tools {
        let r = caixa(x);
        if a().tool == t {
            realce(r);
        }
        br.SetColor(&tinta(0.85));
        let g = match t {
            T_PEN => 0xE76D,
            T_HILITE => 0xE7E6,
            T_RECT => 0xE739,
            T_OVAL => 0xEA3A,
            T_ARROW => 0xE72A,
            T_TEXT => 0xE8D2,
            T_SIGN => 0xEE56,
            T_CROP => 0xE7A8,
            T_NOTE => 0xE70B,
            _ => 0,
        };
        if g != 0 {
            glyph(rt, br, g, r);
        } else {
            icone(rt, br, t, r);
        }
        a().mbtns.push(MBtn { kind: 0, arg: t, r });
        x += passo;
    }
    x += passo * 0.3;
    for (i, c) in COLORS.iter().enumerate() {
        let w_ = passo * 0.75;
        let ce = pt(x + w_ / 2.0, meio);
        let raio = (w_ / 2.0 - 3.0).clamp(5.0, 9.0);
        br.SetColor(c);
        rt.FillEllipse(&ell(ce, raio, raio), br);
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.3), col(0.0, 0.0, 0.0, 0.25)));
        rt.DrawEllipse(&ell(ce, raio, raio), br, 1.0, None);
        if i == a().color {
            br.SetColor(&col(0.04, 0.52, 1.0, 1.0));
            rt.DrawEllipse(&ell(ce, raio + 3.0, raio + 3.0), br, 1.8, None);
        }
        a().mbtns.push(MBtn { kind: 1, arg: i as i32, r: rf(x, meio - 12.0, x + w_, meio + 12.0) });
        x += w_;
    }
    x += passo * 0.3;
    // espessura e tamanho da letra (cada clique passa para o próximo)
    let r = caixa(x);
    br.SetColor(&tinta(0.85));
    icone(rt, br, -1, r);
    a().mbtns.push(MBtn { kind: 5, arg: 0, r });
    x += passo;
    let r = caixa(x);
    br.SetColor(&tinta(0.85));
    txt(rt, br, ["a", "Aa", "AA"][a().corpo.min(2)], &a().tf_empty, r, false);
    a().mbtns.push(MBtn { kind: 6, arg: 0, r });
    x += passo;
    for &(qual, c) in extras {
        let r = caixa(x);
        br.SetColor(&tinta(0.85));
        icone(rt, br, qual, r);
        a().mbtns.push(MBtn { kind: 7, arg: c, r });
        x += passo;
    }
    for (kind, g, pode) in [(2, 0xE7A7u16, doc::pode_desfazer()), (4, 0xE7A6, doc::pode_refazer())] {
        let r = caixa(x);
        br.SetColor(&tinta(if pode { 0.85 } else { 0.35 }));
        glyph(rt, br, g, r);
        a().mbtns.push(MBtn { kind, arg: 0, r });
        x += passo;
    }
    let ok = rf(wd - 72.0, meio - 13.0, wd - 12.0, meio + 13.0);
    br.SetColor(&col(0.04, 0.52, 1.0, 1.0));
    rt.FillRoundedRectangle(&rr(ok, 6.0, 6.0), br);
    br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
    txt(rt, br, "OK", &a().tf_empty, ok, false);
    a().mbtns.push(MBtn { kind: 3, arg: 0, r: ok });
    // o que fazer agora, embaixo da barra
    let cx = side_w() + view_size().0 / 2.0;
    let mut y = TOOLH + MB + 8.0;
    let (frase, acao) = if a().selecao.is_some() {
        (tr("Enter recorta. Ctrl+C copia a área."), Some(("Recortar", C_RECORTAR)))
    } else if a().mascara.is_some() {
        (tr("Delete apaga a área marcada de vermelho."), Some(("Apagar", C_APAGAR)))
    } else {
        let f = match a().tool {
            T_SIGN if a().sign.is_empty() || a().sign_capture => tr("Desenhe a assinatura na página; ela fica guardada."),
            T_SIGN => tr("Clique na página para pôr a assinatura. Botão direito: desenhar outra."),
            T_REDACT => tr("Arraste sobre o que esconder. Ao salvar, sai do arquivo de vez."),
            T_WAND => tr("Arraste sobre o fundo; quanto mais longe, mais cores entram."),
            _ => String::new(),
        };
        (f, None)
    };
    if !frase.is_empty() {
        pilula(rt, br, cx, y, &frase);
        y += 30.0;
    }
    if let Some((rotulo, c)) = acao {
        let r = rf(cx - 60.0, y, cx + 60.0, y + 26.0);
        br.SetColor(&col(0.04, 0.52, 1.0, 1.0));
        rt.FillRoundedRectangle(&rr(r, 13.0, 13.0), br);
        br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
        txt(rt, br, &tr(rotulo), &a().tf_thumb, r, false);
        a().mbtns.push(MBtn { kind: 7, arg: c, r });
    }
}

// ------------------------------------------------------------------ páginas

/// o bitmap de uma página de PDF, escurecido no modo escuro se o Ajuste pedir
pub fn bitmap_pdf(rt: &ID2D1RenderTarget, w_: u32, h: u32, px: &[u8]) -> Option<ID2D1Bitmap> {
    if a().prefs.pdf_escuro && dark() {
        let mut c = px.to_vec();
        imagem::escurecer(&mut c);
        make_bitmap(rt, w_, h, &c)
    } else {
        make_bitmap(rt, w_, h, px)
    }
}

pub fn bitmap_da_imagem(rt: &ID2D1RenderTarget, img: &imagem::Img) -> Option<ID2D1Bitmap> {
    if img.vazia() {
        return None;
    }
    // uma foto maior que o maior bitmap da placa de vídeo aparece reduzida
    let max = unsafe { rt.GetMaximumBitmapSize() };
    if img.w > max || img.h > max {
        let m = imagem::reduzir(img, max);
        make_bitmap(rt, m.w, m.h, &m.px)
    } else {
        make_bitmap(rt, img.w, img.h, &img.px)
    }
}

unsafe fn paginas_na_tela(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool) {
    let (vw, vh) = view_size();
    let tb = a().tb;
    let xs = side_w();
    let (pl, tw, _) = layout();
    let (z, s) = (zoom(), sc());
    rt.PushAxisAlignedClip(&rf(xs, tb, xs + vw, tb + vh), D2D1_ANTIALIAS_MODE_ALIASED);
    for p in &pl {
        let r = page_rect_of(p, tw, vw);
        if r.bottom < tb - 200.0 || r.top > tb + vh + 200.0 {
            continue;
        }
        let idx = p.1;
        if a().pdf {
            // pede a página na resolução da tela (de novo se o zoom mudou bastante)
            let mais = if a().lupa { 2.5 } else { 1.0 };
            let want = 6000.min(((r.right - r.left) * s * mais).round() as i32);
            let pg = &mut a().pages[idx];
            if !pg.pending && (pg.rendered_w == 0 || (pg.rendered_w - want).abs() > want / 6) {
                pg.pending = true;
                render::request(idx as i32, want, false);
            }
            br.SetColor(&col(0.0, 0.0, 0.0, 0.18));
            rt.FillRectangle(&rf(r.left + 1.0, r.top + 2.0, r.right + 1.0, r.bottom + 3.0), br);
            br.SetColor(&if a().prefs.pdf_escuro && dark { col(0.1, 0.1, 0.1, 1.0) } else { col(1.0, 1.0, 1.0, 1.0) });
            rt.FillRectangle(&r, br);
        }
        let bmp = if a().pdf { a().pages[idx].bmp.clone().or_else(|| a().pages[idx].mini.clone()) } else { a().previa.clone().or_else(|| a().pages[idx].bmp.clone()) };
        if let Some(bmp) = bmp {
            rt.DrawBitmap(&bmp, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
        }
        // num PDF as páginas na tela já vão sendo lidas, para o arrasto selecionar na hora
        if a().pdf && a().foto.is_none() {
            busca::pedir(idx);
        }
        busca::marcar(rt, br, idx, r, z);
        let editando = a().text_edit.filter(|_| !a().text.0.is_null());
        for (i, an) in a().anns.iter().enumerate() {
            if an.page == idx as i32 && editando != Some(i) {
                marca::desenhar(rt, an, r, z, false);
            }
        }
        if a().drawing && a().cur.page == idx as i32 {
            marca::desenhar(rt, &a().cur, r, z, false);
        }
        if a().markup {
            marca::desenhar_escolha(rt, br, idx as i32, r, z);
        }
        if !a().pdf {
            marca::desenhar_mascara(rt, r);
        }
        if let Some((p0, p1)) = a().selecao.filter(|_| a().sel_pg == idx as i32) {
            let area = Ann { page: idx as i32, tool: T_CROP, pts: vec![p0, p1], ..Default::default() };
            marca::desenhar(rt, &area, r, z, false);
        }
    }
    edicao::pintar(rt, br);
    if a().lupa {
        lupa(rt, br, &pl, tw);
    }
    rt.PopAxisAlignedClip();
}

/// a lupa: um círculo que mostra 2,5 vezes maior o que está embaixo do ponteiro
unsafe fn lupa(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, pl: &[(RectF, usize)], tw: f32) {
    let m = a().mouse;
    let (vw, _) = view_size();
    let Some((r, idx)) = pl.iter().map(|p| (page_rect_of(p, tw, vw), p.1)).find(|(r, _)| hit(r, m.x, m.y)) else { return };
    let bmp = if a().pdf { a().pages[idx].bmp.clone() } else { a().pages[idx].bmp.clone() };
    let Some(bmp) = bmp else { return };
    let tam = bmp.GetSize();
    let k = 2.5;
    let (ex, ey) = ((r.right - r.left) / tam.width * k, (r.bottom - r.top) / tam.height * k);
    let props = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
    let Ok(pincel) = rt.CreateBitmapBrush(&bmp, Some(&props), None) else { return };
    let mut t = mat::ident();
    t.M11 = ex;
    t.M22 = ey;
    t.M31 = m.x + (r.left - m.x) * k;
    t.M32 = m.y + (r.top - m.y) * k;
    pincel.SetTransform(&t);
    let circulo = ell(m, 90.0, 90.0);
    br.SetColor(&col(0.5, 0.5, 0.5, 1.0));
    rt.FillEllipse(&circulo, br);
    rt.FillEllipse(&circulo, &pincel);
    br.SetColor(&col(1.0, 1.0, 1.0, 0.9));
    rt.DrawEllipse(&circulo, br, 3.0, None);
    br.SetColor(&col(0.0, 0.0, 0.0, 0.3));
    rt.DrawEllipse(&ell(m, 91.5, 91.5), br, 1.0, None);
}

// ------------------------------------------------------------------ barra de ferramentas

unsafe fn barra(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, wd: f32) {
    let xs = side_w();
    let pdf = a().pdf;
    let empty = a().pages.is_empty();
    br.SetColor(&c2(dark, col(0.17, 0.17, 0.18, 1.0), col(0.965, 0.965, 0.965, 1.0)));
    rt.FillRectangle(&rf(xs, 0.0, wd, TOOLH), br);
    if xs > 0.0 {
        br.SetColor(&c2(dark, col(0.17, 0.165, 0.16, 1.0), col(0.93, 0.93, 0.925, 1.0)));
        rt.FillRectangle(&rf(0.0, 0.0, xs - 0.5, TOOLH), br);
    }
    br.SetColor(&c2(dark, col(0.0, 0.0, 0.0, 0.6), col(0.0, 0.0, 0.0, 0.14)));
    rt.DrawLine(pt(0.0, TOOLH - 0.5), pt(wd, TOOLH - 0.5), br, 1.0, None);
    let name = if a().path.is_empty() { tr(if empty { "Pré-Visualização" } else { "Sem título" }) } else { sistema::file_name(&a().path) };
    let mut sub = String::new();
    if !empty {
        sub = if pdf {
            cf!(tr("Página %d de %d"), current_page() as i32 + 1, a().pages.len() as i32)
        } else {
            format!("{} × {}", a().img.w, a().img.h)
        };
        if doc::sujo() {
            sub = format!("{}   {sub}", tr("Editado"));
        }
    }
    let unified = a().unified;
    let rd = recuo_dir();
    let tem_lateral = lateral::tem();
    // onde o título começa
    let mut tx = if unified {
        if xs > 0.0 {
            xs + 12.0
        } else if tem_lateral {
            // a faixa dos três botões (79), o botão da barra lateral (50) e as margens
            comum::semaforo::faixa_esq() + 67.0
        } else {
            comum::semaforo::faixa_esq() + 17.0
        }
    } else if tem_lateral && xs == 0.0 {
        66.0
    } else {
        xs + 16.0
    };
    // botões: (glifo, id), da direita para a esquerda
    let redondos = [(0xE721, B_FIND), (0xE712, B_MAIS), (0xE78C, B_EXPORT), (0xE7AD, B_ROT), (0xE70F, B_MARK)];
    let capsula = [(0xE71F, B_OUT), (0xE9A6, B_FIT), (0xE8A3, B_IN)];
    let esquerda = [(0xE946, B_INFO), (0xE8C8, B_COPY), (0xE8D2, B_OCR), (0xE749, B_PRINT)];
    a().btns.clear();
    let (alto, passo, lado) = if unified { (8.0, 44.0, 36.0) } else { (TOOLH / 2.0 - 15.0, 38.0, 34.0) };
    let altura = if unified { 36.0 } else { 30.0 };
    // o título nunca some: nas janelas estreitas os botões da esquerda saem (estão todos no menu "...")
    let minimo = tx + 110.0;
    let mut bx = wd - if unified { 8.0 } else { 14.0 } - rd;
    for (g, id) in redondos {
        let r = rf(bx - lado, alto, bx, alto + altura);
        if unified {
            glass(rt, br, dark, r);
        }
        a().btns.push(Btn { glyph: g, id, r });
        bx -= passo;
    }
    if unified {
        let cap = rf(bx - 108.0, 8.0, bx, 44.0);
        if cap.left > minimo {
            glass(rt, br, dark, cap);
            for (k, (g, id)) in capsula.into_iter().enumerate() {
                let x = cap.left + 2.0 + 35.0 * k as f32;
                a().btns.push(Btn { glyph: g, id, r: rf(x, 8.0, x + 34.0, 44.0) });
            }
            bx = cap.left - 8.0;
        }
    } else {
        for (g, id) in capsula.into_iter().rev() {
            if bx - lado > minimo {
                a().btns.push(Btn { glyph: g, id, r: rf(bx - lado, alto, bx, alto + altura) });
                bx -= passo;
            }
        }
    }
    for (g, id) in esquerda {
        if bx - lado > minimo {
            let r = rf(bx - lado, alto, bx, alto + altura);
            if unified {
                glass(rt, br, dark, r);
            }
            a().btns.push(Btn { glyph: g, id, r });
            bx -= passo;
        }
    }
    if tem_lateral {
        let sx = if xs > 0.0 {
            xs - 58.0
        } else if unified {
            comum::semaforo::faixa_esq() + 5.0
        } else {
            8.0
        };
        let r = rf(sx, alto, sx + 50.0, alto + altura);
        if unified {
            glass(rt, br, dark, r);
        }
        a().btns.push(Btn { glyph: 0xE8A0, id: B_SIDE, r });
    }
    let hover = a().hover_btn;
    for i in 0..a().btns.len() {
        let (id, r, g) = (a().btns[i].id, a().btns[i].r, a().btns[i].glyph);
        let raio = if unified { 18.0 } else { 7.0 };
        if i as i32 == hover || (id == B_MARK && a().markup) {
            br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.12), col(0.0, 0.0, 0.0, 0.07)));
            rt.FillRoundedRectangle(&rr(r, raio, raio), br);
        }
        if id == a().pressed {
            br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.24), col(0.0, 0.0, 0.0, 0.16)));
            rt.FillRoundedRectangle(&rr(rf(r.left + 1.0, r.top + 1.0, r.right - 1.0, r.bottom - 1.0), raio - 1.0, raio - 1.0), br);
        }
        if id == B_COPY && a().copiado {
            br.SetColor(&col(0.13, 0.66, 0.31, 1.0));
            rt.FillRoundedRectangle(&rr(r, raio, raio), br);
            br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
            glyph(rt, br, 0xE73E, r);
            continue;
        }
        let off = empty && id != B_MAIS;
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, if off { 0.3 } else { 0.85 }), col(0.0, 0.0, 0.0, if off { 0.25 } else { 0.75 })));
        if id == B_SIDE {
            let (cx, cy) = (r.left + 19.0, (r.top + r.bottom) / 2.0);
            rt.DrawRoundedRectangle(&rr(rf(cx - 8.0, cy - 6.5, cx + 8.0, cy + 6.5), 2.5, 2.5), br, 1.3, None);
            rt.DrawLine(pt(cx - 3.0, cy - 6.0), pt(cx - 3.0, cy + 6.0), br, 1.3, None);
            draw_polyline(rt, br, &[pt(r.right - 17.0, cy - 1.5), pt(r.right - 14.0, cy + 1.5), pt(r.right - 11.0, cy - 1.5)], 1.3, false, None);
            continue;
        }
        glyph(rt, br, g, r);
    }
    // o ícone do documento: arrastar leva o arquivo (para um e-mail, a Mesa...)
    a().proxy = RectF::default();
    if !empty && !a().path.is_empty() && tx + 80.0 < bx {
        let r = rf(tx - 3.0, 9.0, tx + 13.0, 29.0);
        a().proxy = r;
        br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
        rt.FillRectangle(&rf(r.left + 2.0, r.top + 3.0, r.right - 2.0, r.bottom - 3.0), br);
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.6), col(0.0, 0.0, 0.0, 0.45)));
        rt.DrawRectangle(&rf(r.left + 2.0, r.top + 3.0, r.right - 2.0, r.bottom - 3.0), br, 1.0, None);
        br.SetColor(&if pdf { col(0.9, 0.25, 0.2, 1.0) } else { col(0.15, 0.55, 0.95, 1.0) });
        rt.FillRectangle(&rf(r.left + 4.0, r.bottom - 9.0, r.right - 4.0, r.bottom - 5.0), br);
        tx += 18.0;
    }
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.92), col(0.0, 0.0, 0.0, 0.88)));
    txt(rt, br, &name, &a().tf_title, rf(tx, 8.0, bx - 4.0, 28.0), true);
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.5), col(0.0, 0.0, 0.0, 0.5)));
    let sx = tx - if a().proxy.right > 0.0 { 18.0 } else { 0.0 };
    // o zoom só quando cabe inteiro
    if !empty && bx - 4.0 - sx >= if doc::sujo() { 180.0 } else { 130.0 } {
        sub += &format!("   {}%", (zoom() * 100.0).round() as i32);
    }
    txt(rt, br, &sub, &a().tf_sub, rf(sx, 29.0, bx - 4.0, 47.0), true);
    if unified && a().foto.is_some() {
        // no --foto não há a WacOSWindow.dll: os três botões vão desenhados aqui, onde ela os poria
        for (k, c) in semaforo::pick([col(1.0, 0.373, 0.345, 1.0), col(0.996, 0.737, 0.180, 1.0), col(0.157, 0.784, 0.251, 1.0)], semaforo::Kind::Fill).iter().enumerate() {
            let ce = pt(semaforo::luz_x(k as i32, wd, 26.0, 23.0), 26.0);
            br.SetColor(c);
            rt.FillEllipse(&ell(ce, 7.0, 7.0), br);
        }
    }
}

/// painel Texto Detectado por cima da pagina
unsafe fn painel_texto(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, dark: bool, wd: f32, vh: f32) {
    let top = a().tb;
    let pw = 520.0f32.min(wd - 48.0);
    let ph = 340.0f32.min((vh - 16.0).max(160.0));
    let x = (wd - pw) / 2.0;
    let y = top + ((vh - ph) / 2.0).max(8.0);
    let area = rf(x, y, x + pw, y + ph);
    a().ocr_area = area;
    for k in (1..=3).rev() {
        let k = k as f32;
        br.SetColor(&col(0.0, 0.0, 0.0, if dark { 0.07 } else { 0.035 }));
        rt.FillRoundedRectangle(&rr(rf(area.left - k, area.top + k, area.right + k, area.bottom + k * 1.4), 13.0 + k, 13.0 + k), br);
    }
    br.SetColor(&c2(dark, col(0.19, 0.19, 0.20, 1.0), col(0.97, 0.97, 0.97, 1.0)));
    rt.FillRoundedRectangle(&rr(area, 13.0, 13.0), br);
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.10), col(0.0, 0.0, 0.0, 0.10)));
    rt.DrawRoundedRectangle(&rr(rf(area.left + 0.5, area.top + 0.5, area.right - 0.5, area.bottom - 0.5), 13.0, 13.0), br, 1.0, None);
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.95), col(0.0, 0.0, 0.0, 0.88)));
    txt(rt, br, &tr("Texto Detectado"), &a().tf_title, rf(area.left + 18.0, area.top + 12.0, area.right - 48.0, area.top + 34.0), true);
    let f = rf(area.right - 40.0, area.top + 8.0, area.right - 12.0, area.top + 36.0);
    a().ocr_fechar = f;
    if a().pressed == B_FECHA_TEXTO {
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.16), col(0.0, 0.0, 0.0, 0.10)));
        rt.FillRoundedRectangle(&rr(f, 6.0, 6.0), br);
    }
    br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.6), col(0.0, 0.0, 0.0, 0.55)));
    glyph(rt, br, 0xE711, f);
    // o texto, com rolagem pela roda do mouse
    let corpo = rf(area.left + 18.0, area.top + 44.0, area.right - 18.0, area.bottom - 54.0);
    rt.PushAxisAlignedClip(&corpo, D2D1_ANTIALIAS_MODE_ALIASED);
    let all = a().ocr_linhas.join("\n");
    let mut altura = 0.0f32;
    if let Ok(lay) = dw().CreateTextLayout(&w(&all), &a().tf_corpo, (corpo.right - corpo.left).max(10.0), 20000.0) {
        let mut m = DWRITE_TEXT_METRICS::default();
        if lay.GetMetrics(&mut m).is_ok() {
            altura = m.height;
        }
        br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.92), col(0.0, 0.0, 0.0, 0.86)));
        rt.DrawTextLayout(pt(corpo.left, corpo.top - a().ocr_scroll), &lay, br, D2D1_DRAW_TEXT_OPTIONS_CLIP);
    }
    a().ocr_altura = altura;
    rt.PopAxisAlignedClip();
    let cp = rf(area.right - 116.0, area.bottom - 44.0, area.right - 18.0, area.bottom - 14.0);
    a().ocr_copiar = cp;
    if a().copiado_txt {
        br.SetColor(&col(0.13, 0.66, 0.31, 1.0));
        rt.FillRoundedRectangle(&rr(cp, 7.0, 7.0), br);
        br.SetColor(&col(1.0, 1.0, 1.0, 1.0));
        txt(rt, br, &tr("Copiado"), &a().tf_thumb, cp, false);
    } else {
        let azul = if !a().ocr_ok { 0.35 } else if a().pressed == B_COPIA_TUDO { 0.75 } else { 1.0 };
        br.SetColor(&col(0.04, 0.52, 1.0, azul));
        rt.FillRoundedRectangle(&rr(cp, 7.0, 7.0), br);
        br.SetColor(&col(1.0, 1.0, 1.0, if a().ocr_ok { 1.0 } else { 0.55 }));
        txt(rt, br, &tr("Copiar Tudo"), &a().tf_thumb, cp, false);
    }
}

// ------------------------------------------------------------------ tudo

pub fn paint() {
    create_res();
    let (Some(rt), Some(br)) = (a().rt.clone(), a().br.clone()) else { return };
    let dark = dark();
    let (vw, vh) = view_size();
    let tb = a().tb;
    unsafe {
        rt.BeginDraw();
        let fundo = if a().apresentando {
            col(0.0, 0.0, 0.0, 1.0)
        } else {
            TELAS.get(a().prefs.tela).and_then(|t| t.1).unwrap_or(c2(dark, col(0.118, 0.118, 0.122, 1.0), col(0.89, 0.89, 0.90, 1.0)))
        };
        rt.Clear(Some(&fundo));
        let xs = side_w();
        if lateral::folha() {
            rt.PushAxisAlignedClip(&rf(0.0, tb, vw, tb + vh), D2D1_ANTIALIAS_MODE_ALIASED);
            lateral::pintar_folha(&rt, &br, dark, vw, vh);
            rt.PopAxisAlignedClip();
        } else {
            paginas_na_tela(&rt, &br, dark);
        }
        lateral::pintar(&rt, &br, dark, vh);
        if a().pages.is_empty() {
            let t = if !a().error.is_empty() {
                a().error.clone()
            } else if a().path.is_empty() {
                tr("Abra uma imagem ou um PDF (Ctrl+O) ou solte um arquivo aqui.")
            } else {
                tr("Abrindo…")
            };
            br.SetColor(&c2(dark, col(1.0, 1.0, 1.0, 0.5), col(0.0, 0.0, 0.0, 0.5)));
            txt(&rt, &br, &t, &a().tf_empty, rf(xs + 20.0, tb, xs + vw - 20.0, tb + vh), false);
        }
        let wd = vw + xs;
        if a().apresentando {
            a().btns.clear();
            a().mbtns.clear();
            let n = if a().pdf { a().pages.len() } else { a().list.len() };
            if n > 1 {
                let i = if a().pdf { current_page() } else { a().list.iter().position(|x| x.eq_ignore_ascii_case(&a().path)).unwrap_or(0) };
                let mut s = cf!(tr("%d de %d"), i as i32 + 1, n as i32);
                if a().pausada {
                    s = format!("{s}   {}", tr("Pausada"));
                }
                pilula(&rt, &br, wd / 2.0, vh - 36.0, &s);
            }
        } else {
            barra(&rt, &br, dark, wd);
        }
        if a().ocr {
            painel_texto(&rt, &br, dark, wd, vh);
        }
        barra_marcar(&rt, &br, dark, wd);
        busca::pintar_barra(&rt, &br, dark, wd);
        painel::pintar(&rt, &br, dark, wd);
        if let Err(e) = rt.EndDraw(None, None) {
            if e.code() == D2DERR_RECREATE_TARGET {
                drop_res();
            }
        }
    }
}
