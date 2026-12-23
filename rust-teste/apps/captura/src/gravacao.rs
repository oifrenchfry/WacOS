//! A gravação na tela: começa pela barra do Win+Shift+5 (gravar a tela inteira ou um pedaço), mostra um botão Parar
//! que não aparece no vídeo e, ao parar (o botão, ou Win+Shift+5 de novo), salva "Gravação de Tela ….mp4" na pasta das
//! capturas, com a miniatura.

use super::*;

pub const WM_APP_GRAVOU: u32 = WM_APP + 2;
pub const T_GRAVA: usize = 8;

pub struct Gravacao {
    g: gravar::Gravador,
    botao: Layer,
    pos: POINT,
    mon: Mon,
    inicio: std::time::Instant,
}

extern "system" fn botao_proc(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONUP => {
                let _ = PostMessageW(a().msg, WM_APP_GRAVOU, WPARAM(0), LPARAM(0));
            }
            _ => return DefWindowProcW(h, m, w_, l),
        }
        LRESULT(0)
    }
}

pub fn pintar() {
    let Some(x) = a().gravacao.as_ref() else { return };
    let Some(rt) = x.botao.rt.clone() else { return };
    let (w_, h, sc) = (x.botao.w as f32, x.botao.hh as f32, x.mon.sc);
    let s = x.inicio.elapsed().as_secs();
    unsafe {
        let Ok(rtb) = rt.cast::<ID2D1RenderTarget>() else { return };
        let Ok(br) = rt.CreateSolidColorBrush(&col(0.0, 0.0, 0.0, 1.0), None) else { return };
        rt.BeginDraw();
        rt.Clear(Some(&col(0.0, 0.0, 0.0, 0.0)));
        br.SetColor(&col(0.13, 0.13, 0.14, 0.94));
        rt.FillRoundedRectangle(&rr(rf(0.0, 0.0, w_, h), h / 2.0, h / 2.0), &br);
        br.SetColor(&col(1.0, 0.27, 0.23, 1.0));
        rt.FillRoundedRectangle(&rr(rf(14.0 * sc, h / 2.0 - 6.0 * sc, 26.0 * sc, h / 2.0 + 6.0 * sc), 2.5 * sc, 2.5 * sc), &br);
        let f = fmt(13.0 * sc, DWRITE_FONT_WEIGHT_MEDIUM);
        let t = format!("{}  {}:{:02}", tr("Parar"), s / 60, s % 60);
        text(&rtb, &br, &t, &f, rf(32.0 * sc, 0.0, w_ - 8.0 * sc, h), col(1.0, 1.0, 1.0, 0.95), DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = rt.EndDraw(None, None);
    }
    x.botao.show(x.pos, 255);
}

/// onde vai o botão: no alto do monitor; se cair em cima do pedaço gravado, embaixo dele ou no pé
fn lugar(m: &Mon, r: RECT, w_: i32, h: i32) -> POINT {
    let x = (m.work.left + m.work.right - w_) / 2;
    let folga = (10.0 * m.sc) as i32;
    let livre = |y: i32| y >= m.work.top && y + h <= m.work.bottom && (y + h <= r.top || y >= r.bottom || x + w_ <= r.left || x >= r.right);
    let alto = m.work.top + folga;
    let y = [alto, r.bottom + folga, r.top - h - folga, m.work.bottom - h - folga].into_iter().find(|&y| livre(y)).unwrap_or(alto);
    POINT { x, y }
}

pub fn comecar(j: &Job) {
    if a().gravacao.is_some() {
        return;
    }
    let mons = monitors();
    let i = match j.kind {
        JobKind::Region => mon_index_at(&mons, center(&j.r)),
        JobKind::Screens if j.mon >= 0 => Some(j.mon as usize),
        JobKind::Screens => mons.iter().position(|m| m.primary),
        JobKind::Window => None,
    };
    let Some(m) = i.and_then(|i| mons.get(i)).copied() else { return };
    // um pedaço que passa de um monitor para outro grava a parte deste
    let r = match j.kind {
        JobKind::Region => RECT { left: j.r.left.max(m.rc.left), top: j.r.top.max(m.rc.top), right: j.r.right.min(m.rc.right), bottom: j.r.bottom.min(m.rc.bottom) },
        _ => m.rc,
    };
    let pasta = dest_folder();
    let st = app2d::local_now();
    let base = cf!(tr("Gravação de Tela %04d-%02d-%02d às %02d.%02d.%02d"), st.wYear as i32, st.wMonth as i32, st.wDay as i32, st.wHour as i32, st.wMinute as i32, st.wSecond as i32);
    let mut caminho = format!("{pasta}\\{base}.mp4");
    let mut n = 2;
    while std::path::Path::new(&caminho).exists() {
        caminho = format!("{pasta}\\{base} {n}.mp4");
        n += 1;
    }
    unsafe {
        let _ = DwmFlush(); // a barra e o escurecido já saíram da tela
    }
    let c = &a().cfg;
    let g = gravar::iniciar(gravar::Pedido { monitor: m.h.0 as isize, recorte: offset(r, -m.rc.left, -m.rc.top), caminho, som: c.som, microfone: c.microfone }, a().msg, WM_APP_GRAVOU);
    let (bw, bh) = ((132.0 * m.sc) as i32, (34.0 * m.sc) as i32);
    let mut botao = Layer::default();
    if botao.create(w!("SequoiaCapturaParar"), Some(botao_proc), bw, bh, WS_EX_NOACTIVATE) {
        unsafe {
            let _ = SetWindowDisplayAffinity(botao.h, WDA_EXCLUDEFROMCAPTURE);
        }
    }
    a().gravacao = Some(Gravacao { g, botao, pos: lugar(&m, r, bw, bh), mon: m, inicio: std::time::Instant::now() });
    pintar();
    unsafe {
        SetTimer(a().msg, T_GRAVA, 500, None);
    }
}

/// para e salva (também quando a gravação parou sozinha, por erro)
pub fn parar() {
    let Some(mut x) = a().gravacao.take() else { return };
    unsafe {
        let _ = KillTimer(a().msg, T_GRAVA);
    }
    x.botao.destroy();
    let r = x.g.terminar();
    if !r.ok {
        let _ = std::fs::remove_file(&r.caminho);
        app2d::message_box(&tr("Não foi possível gravar a tela."), &tr("Captura de Tela"), MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST);
        return;
    }
    let p = wz(&r.caminho);
    unsafe { SHChangeNotify(SHCNE_CREATE, SHCNF_PATHW | SHCNF_FLUSHNOWAIT, Some(p.as_ptr() as *const c_void), None) };
    if r.sem_som {
        app2d::message_box(&tr("O vídeo foi salvo, mas o Windows não deixou gravar o som pedido. Verifique o dispositivo de som e o acesso ao microfone."), &tr("Captura de Tela"), MB_OK | MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST);
    }
    if a().cfg.thumb {
        show_thumb(&Img { w: r.w, h: r.h, px: r.px, alpha: false }, &r.caminho, &x.mon);
    }
}
