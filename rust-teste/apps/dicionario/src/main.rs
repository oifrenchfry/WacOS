//! Dicionário (o Dictionary do macOS): definições do Wiktionary (em inglês, de palavras de várias línguas), sinônimos
//! do Datamuse (só em inglês) e o resumo da Wikipedia na língua do WacOS, juntos em "Todos" ou um de cada vez.
//! Clicar numa palavra procura por ela. Precisa de internet. Histórico e tamanho do texto em
//! %APPDATA%\Shell\dicionario.txt.
//!
//!   WacOSDictionary [palavra] [--foto saida.png]
#![windows_subsystem = "windows"]

mod texto;

use std::sync::atomic::{AtomicU32, Ordering};

use comum::app2d::{self, *};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use texto::{Bloco, Estilo};

const BARRA: f32 = 52.0;
const LADO: f32 = 200.0;
const ROW: f32 = 28.0;
const WM_RESPOSTA: u32 = WM_APP + 5;
const WM_SUGESTOES: u32 = WM_APP + 6;
const WM_FIELDLOST: u32 = WM_APP + 77;
const TIMER_DIGITACAO: usize = 1;
const AGENTE_TES: &str = "WacOS-Dictionary/1.0";
const HOST_TES: &str = "api.datamuse.com";
/// a faixa das fontes, embaixo da barra
const FAIXA: f32 = 34.0;
const AGENTE: &str = "WacOS-Dictionary/1.0";
const HOST_DIC: &str = "en.wiktionary.org";

const DIC: usize = 0;
const TES: usize = 1;
const WIKI: usize = 2;
/// a aba 0 junta as três fontes; as outras são uma fonte (aba - 1)
const TODAS: usize = 0;

/// (fonte, pedido, blocos; None = não achou; Err = sem rede)
type Resposta = (usize, u32, std::result::Result<Option<Vec<Bloco>>, ()>);

#[derive(Clone, Copy)]
enum Alvo {
    Busca,
    Voltar,
    Avancar,
    Aba(usize),
    Item(usize),
    Texto(i8),
}

#[derive(Default)]
struct App {
    palavra: String,
    aba: usize,
    /// por fonte: None = ainda não veio
    conteudo: [Option<std::result::Result<Option<Vec<Bloco>>, ()>>; 3],
    pedidas: [bool; 3],
    /// tamanho do texto (1.0 = normal)
    escala: f32,
    /// o texto desenhado, para saber em que palavra se clicou: (layout, x, y, texto)
    textos: Vec<(IDWriteTextLayout, f32, f32, Vec<u16>)>,
    sobre_palavra: bool,
    sugestoes: Vec<String>,
    digitado: String,
    historico: Vec<String>,
    pos: usize,
    recentes: Vec<String>,
    scroll: f32,
    altura: f32,
    hits: Vec<(Alvo, RectF)>,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}
static PEDIDO: AtomicU32 = AtomicU32::new(0);
static PEDIDO_SUG: AtomicU32 = AtomicU32::new(0);

fn lingua_wiki() -> String {
    let c = idioma::code().to_lowercase();
    c.split(['-', '_']).next().filter(|s| !s.is_empty()).unwrap_or("en").to_string()
}

fn caminho_titulo(p: &str) -> String {
    rede::url_encode(&p.trim().replace(' ', "_"))
}

fn enviar<T>(h: usize, m: u32, w_: usize, v: T) {
    let p = Box::into_raw(Box::new(v));
    unsafe {
        if PostMessageW(HWND(h as *mut _), m, WPARAM(w_), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

fn salvar() {
    if modo_foto() {
        return;
    }
    let mut v = vec![format!("#tam={:.2}", a().escala)];
    v.extend(a().recentes.iter().cloned());
    write_lines(&data_path("dicionario.txt"), &v);
}

fn buscar(fonte: usize, palavra: String, pedido: u32) {
    let h = wnd().0 as usize;
    let lingua = lingua_wiki();
    let (rotulo_syn, rotulo_ant) = (tr("SINÔNIMOS"), tr("ANTÔNIMOS"));
    std::thread::spawn(move || {
        let r: std::result::Result<Option<Vec<Bloco>>, ()> = if fonte == TES {
            let pegar = |rel: &str| {
                rede::get(HOST_TES, &format!("/words?max=60&{rel}={}", rede::url_encode(&palavra.to_lowercase())), AGENTE_TES, 1 << 20)
                    .map(|b| String::from_utf8_lossy(&b).into_owned())
                    .ok_or(())
            };
            pegar("rel_syn").and_then(|syn| pegar("rel_ant").map(|ant| texto::sinonimos(&syn, &ant, &palavra, &rotulo_syn, &rotulo_ant)))
        } else if fonte == DIC {
            let pegar = |p: &str| rede::get(HOST_DIC, &format!("/api/rest_v1/page/definition/{}", caminho_titulo(p)), AGENTE, 2 << 20).ok_or(());
            pegar(&palavra).and_then(|b| {
                let j = String::from_utf8_lossy(&b).into_owned();
                if let Some(v) = texto::definicoes(&j, &palavra, &lingua) {
                    return Ok(Some(v));
                }
                // o Wiktionary diferencia maiúsculas: "Apple" digitado com a tecla presa vira "apple"
                let minusculas = palavra.to_lowercase();
                if minusculas == palavra {
                    return Ok(None);
                }
                pegar(&minusculas).map(|b| texto::definicoes(&String::from_utf8_lossy(&b), &minusculas, &lingua))
            })
        } else {
            let host = format!("{lingua}.wikipedia.org");
            rede::get(&host, &format!("/api/rest_v1/page/summary/{}", caminho_titulo(&palavra)), AGENTE, 1 << 20)
                .map(|b| texto::resumo(&String::from_utf8_lossy(&b)))
                .ok_or(())
        };
        enviar::<Resposta>(h, WM_RESPOSTA, 0, (fonte, pedido, r));
    });
}

fn sugerir(prefixo: String) {
    let pedido = PEDIDO_SUG.fetch_add(1, Ordering::SeqCst) + 1;
    if prefixo.trim().chars().count() < 2 {
        a().sugestoes.clear();
        invalidate();
        return;
    }
    let h = wnd().0 as usize;
    std::thread::spawn(move || {
        let p = format!("/w/api.php?action=opensearch&format=json&namespace=0&limit=30&search={}", rede::url_encode(prefixo.trim()));
        let v = rede::get(HOST_DIC, &p, AGENTE, 256 * 1024).map(|b| texto::sugestoes(&String::from_utf8_lossy(&b))).unwrap_or_default();
        enviar(h, WM_SUGESTOES, pedido as usize, v);
    });
}

fn fontes_da_aba(aba: usize) -> std::ops::Range<usize> {
    if aba == TODAS {
        DIC..WIKI + 1
    } else {
        aba - 1..aba
    }
}

/// pede o que a aba mostra e ainda não veio (ou falhou)
fn carregar_aba() {
    if a().palavra.is_empty() {
        return;
    }
    for f in fontes_da_aba(a().aba) {
        let falhou = matches!(a().conteudo[f], Some(Err(())));
        if !a().pedidas[f] || falhou {
            a().pedidas[f] = true;
            a().conteudo[f] = None;
            buscar(f, a().palavra.clone(), PEDIDO.load(Ordering::SeqCst));
        }
    }
}

/// o que a aba mostra: os blocos, ou o aviso
fn visivel() -> std::result::Result<Vec<Bloco>, String> {
    let s = a();
    let fontes = fontes_da_aba(s.aba);
    let nomes = [tr("Dicionário"), tr("Sinônimos"), "Wikipedia".to_string()];
    let mut blocos: Vec<Bloco> = Vec::new();
    for f in fontes.clone() {
        if let Some(Ok(Some(b))) = &s.conteudo[f] {
            if s.aba == TODAS {
                // a palavra aparece uma vez só
                let tem_titulo = !blocos.is_empty();
                blocos.push((Estilo::Secao, nomes[f].to_uppercase()));
                blocos.extend(b.iter().filter(|x| !tem_titulo || x.0 != Estilo::Titulo).cloned());
            } else {
                blocos.extend(b.iter().cloned());
            }
        }
    }
    if !blocos.is_empty() {
        Ok(blocos)
    } else if fontes.clone().any(|f| s.conteudo[f].is_none()) {
        Err(tr("Procurando…"))
    } else if fontes.clone().all(|f| matches!(s.conteudo[f], Some(Err(())))) {
        Err(tr("Sem conexão com a internet"))
    } else {
        Err(tr("Nenhuma entrada encontrada"))
    }
}

fn mostrar(palavra: &str) {
    a().palavra = palavra.to_string();
    a().conteudo = [None, None, None];
    a().pedidas = [false; 3];
    a().scroll = 0.0;
    PEDIDO.fetch_add(1, Ordering::SeqCst);
    carregar_aba();
    invalidate();
}

/// palavra nova: entra no histórico (voltar/avançar) e nos recentes
fn procurar(palavra: &str) {
    let p = palavra.split_whitespace().collect::<Vec<_>>().join(" ");
    if p.is_empty() {
        return;
    }
    let s = a();
    if s.historico.get(s.pos) != Some(&p) {
        s.historico.truncate(if s.historico.is_empty() { 0 } else { s.pos + 1 });
        s.historico.push(p.clone());
        s.pos = s.historico.len() - 1;
    }
    s.recentes.retain(|r| r != &p);
    s.recentes.insert(0, p.clone());
    s.recentes.truncate(50);
    salvar();
    a().sugestoes.clear();
    a().digitado.clear();
    mostrar(&p);
}

fn navegar(d: i32) {
    let s = a();
    let n = s.pos as i32 + d;
    if n < 0 || n as usize >= s.historico.len() {
        return;
    }
    s.pos = n as usize;
    let p = s.historico[s.pos].clone();
    mostrar(&p);
}

fn campo_rect() -> RectF {
    let w_ = size().width;
    let larg = 240.0f32.min(w_ * 0.4);
    rf(w_ - CAMPO_BARRA_DIR - larg, 10.0, w_ - CAMPO_BARRA_DIR, 42.0)
}

fn abrir_campo() {
    let r = campo_rect();
    let q = a().digitado.clone();
    field_open(rf(r.left + 30.0, r.top, r.right - 12.0, r.bottom), &q, 13.0, false, |t, key| {
        unsafe {
            let _ = KillTimer(wnd(), TIMER_DIGITACAO);
        }
        if key == VK_ESCAPE.0 as i32 {
            a().digitado.clear();
            a().sugestoes.clear();
        } else if key == 13 {
            procurar(&t);
        } else {
            a().digitado = t;
        }
    });
    unsafe {
        SetTimer(wnd(), TIMER_DIGITACAO, 250, None);
    }
}

fn texto_do_campo() -> Option<String> {
    let h = app2d::s().field.h;
    if h.0.is_null() {
        return None;
    }
    unsafe {
        let mut b = [0u16; 256];
        let n = GetWindowTextW(h, &mut b);
        Some(from_w(&b[..n.max(0) as usize]))
    }
}

/// altura de um texto quebrado em `larg`; desenha quando `em` tem a posição
fn paragrafo(t: &str, f: &IDWriteTextFormat, x: f32, y: f32, larg: f32, cor: Cor, visivel: f32, clicavel: bool) -> f32 {
    unsafe {
        let v = w(t);
        let Ok(l) = dw().CreateTextLayout(&v, f, larg.max(40.0), 100_000.0) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        if l.GetMetrics(&mut m).is_err() {
            return 0.0;
        }
        if y + m.height > 0.0 && y < visivel {
            br().SetColor(&cor);
            rt().DrawTextLayout(pt(x, y), &l, br(), comum::windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            if clicavel {
                a().textos.push((l.clone(), x, y, v.clone()));
            }
        }
        m.height
    }
}

/// a palavra do texto desenhado em (x, y)
fn palavra_no_ponto(x: f32, y: f32) -> Option<String> {
    if x < LADO || y < BARRA + FAIXA {
        return None;
    }
    for (l, lx, ly, v) in &a().textos {
        let (mut fim, mut dentro, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        if unsafe { l.HitTestPoint(x - lx, y - ly, &mut fim, &mut dentro, &mut m) }.is_ok() && dentro.as_bool() {
            return texto::palavra_em(v, m.textPosition as usize);
        }
    }
    None
}

fn formato(tam: f32, peso: DWRITE_FONT_WEIGHT, italico: bool, fam: &str) -> IDWriteTextFormat {
    let estilo = if italico { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
    comum::cjk::format(dw(), fam, peso, estilo, tam, "").expect("CreateTextFormat")
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    a().textos.clear();
    let dark = dark();
    let sz = size();
    let tinta = if dark { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if dark { rgb(152, 152, 157, 1.0) } else { rgb(120, 120, 128, 1.0) };
    let fio = if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) };
    clear(if dark { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) });

    // conteúdo
    let serif = if has_font("Baskerville Old Face") && !idioma::rtl() { "Baskerville Old Face" } else { "Georgia" };
    let x = LADO + 28.0;
    let larg = sz.width - x - 28.0;
    push_clip(rf(LADO, BARRA + FAIXA, sz.width, sz.height));
    let mut y = BARRA + FAIXA + 12.0 - a().scroll;
    let centro = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let aviso = |t: &str| text(t, &centro, rf(LADO, BARRA, sz.width, sz.height - BARRA), cinza);
    let e = a().escala;
    if a().palavra.is_empty() {
        aviso(&tr("Digite uma palavra e aperte Enter"));
    } else {
        match visivel() {
            Err(t) => aviso(&t),
            Ok(blocos) => {
                for (estilo, t) in blocos {
                    let (f, cor, antes, depois, recuo) = match estilo {
                        Estilo::Titulo => (formato(32.0 * e, DWRITE_FONT_WEIGHT_BOLD, false, serif), tinta, 0.0, 8.0, 0.0),
                        Estilo::Secao => (formato(12.0 * e, DWRITE_FONT_WEIGHT_SEMI_BOLD, false, &family()), cinza, 14.0, 6.0, 0.0),
                        Estilo::Classe => (formato(15.0 * e, DWRITE_FONT_WEIGHT_NORMAL, true, serif), cinza, 8.0, 6.0, 0.0),
                        Estilo::Definicao => (formato(16.0 * e, DWRITE_FONT_WEIGHT_NORMAL, false, serif), tinta, 2.0, 4.0, 10.0),
                        Estilo::Exemplo => (formato(14.0 * e, DWRITE_FONT_WEIGHT_NORMAL, true, serif), cinza, 0.0, 4.0, 32.0),
                        Estilo::Corpo => (formato(16.0 * e, DWRITE_FONT_WEIGHT_NORMAL, false, serif), tinta, 4.0, 8.0, 0.0),
                    };
                    y += antes;
                    if estilo == Estilo::Secao {
                        fill(rf(x, y - 4.0, x + larg, y - 3.5), fio, 0.0);
                    }
                    let clicavel = !matches!(estilo, Estilo::Secao | Estilo::Classe);
                    y += paragrafo(&t, &f, x + recuo, y, larg - recuo, cor, sz.height, clicavel) + depois;
                }
                let fonte = match a().aba {
                    TODAS => "Wiktionary & Wikipedia, CC BY-SA 4.0 · Datamuse",
                    x if x == DIC + 1 => "Wiktionary, CC BY-SA 4.0",
                    x if x == TES + 1 => "Datamuse",
                    _ => "Wikipedia, CC BY-SA 4.0",
                };
                y += 16.0;
                y += paragrafo(fonte, &formato(11.0, DWRITE_FONT_WEIGHT_NORMAL, false, &family()), x, y, larg, cinza, sz.height, false);
            }
        }
    }
    a().altura = y + a().scroll - BARRA - FAIXA + 16.0;
    pop_clip();

    // barra lateral: sugestões enquanto digita; senão as recentes
    fill(rf(0.0, 0.0, LADO, sz.height), sidebar_color(), 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, sz.height), fio, 0.0);
    let lista = if a().sugestoes.is_empty() { a().recentes.clone() } else { a().sugestoes.clone() };
    let titulo = if a().sugestoes.is_empty() { tr("Recentes") } else { tr("Sugestões") };
    text(&titulo, &fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(16.0, BARRA, LADO - 8.0, BARRA + 22.0), cinza);
    let linha = fmt(13.0);
    let mut y = BARRA + 24.0;
    for (i, p) in lista.iter().enumerate() {
        if y + ROW > sz.height {
            break;
        }
        let r = rf(8.0, y, LADO - 8.0, y + ROW);
        let sel = *p == a().palavra;
        if sel {
            fill(r, kit::destaque(), 6.0);
        }
        text(p, &linha, rf(r.left + 10.0, r.top, r.right - 6.0, r.bottom), if sel { rgb(255, 255, 255, 1.0) } else { tinta });
        a().hits.push((Alvo::Item(i), r));
        y += ROW;
    }

    // barra de cima
    let x0 = LADO + 12.0;
    let icones = fmt_full(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(&icon_family()));
    for (i, (ic, alvo, on)) in [("\u{E76B}", Alvo::Voltar, a().pos > 0), ("\u{E76C}", Alvo::Avancar, a().pos + 1 < a().historico.len())].into_iter().enumerate() {
        let r = rf(x0 + i as f32 * 36.0, 10.0, x0 + i as f32 * 36.0 + 32.0, 42.0);
        glass_button(r, dark, false);
        text(ic, &icones, r, if on { tinta } else { rgb(150, 150, 150, 0.5) });
        a().hits.push((alvo, r));
        bar_button(r);
    }
    // o tamanho do texto
    for (i, (ic, d, on)) in [("\u{E8E7}", -1i8, a().escala > 0.81), ("\u{E8E8}", 1, a().escala < 1.59)].into_iter().enumerate() {
        let r = rf(x0 + 82.0 + i as f32 * 36.0, 10.0, x0 + 114.0 + i as f32 * 36.0, 42.0);
        glass_button(r, dark, false);
        text(ic, &icones, r, if on { tinta } else { rgb(150, 150, 150, 0.5) });
        a().hits.push((Alvo::Texto(d), r));
        bar_button(r);
    }
    // as fontes
    let centro_b = fmt_wa(12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let abas = [tr("Todos"), tr("Dicionário"), tr("Sinônimos"), "Wikipedia".to_string()];
    let mut ax = x0 + 4.0;
    for (i, nome) in abas.iter().enumerate() {
        let larg = text_w(&centro_b, nome) + 24.0;
        let r = rf(ax, BARRA + 4.0, ax + larg, BARRA + 28.0);
        if a().aba == i {
            fill(r, if dark { rgb(255, 255, 255, 0.14) } else { rgb(0, 0, 0, 0.08) }, 12.0);
        }
        text(nome, &centro_b, r, tinta);
        a().hits.push((Alvo::Aba(i), r));
        ax += larg + 4.0;
    }
    fill(rf(LADO, BARRA + FAIXA - 0.5, sz.width, BARRA + FAIXA), fio, 0.0);
    let cr = campo_rect();
    glass_field(cr, dark);
    icon_search(pt(cr.left + 17.0, (cr.top + cr.bottom) / 2.0), cinza, 0.9);
    if app2d::s().field.h.0.is_null() {
        let q = a().digitado.clone();
        text(&if q.is_empty() { tr("Buscar") } else { q.clone() }, &linha, rf(cr.left + 30.0, cr.top, cr.right - 8.0, cr.bottom), if q.is_empty() { cinza } else { tinta });
    }
    a().hits.push((Alvo::Busca, cr));
    bar_button(cr);
    end_paint();
}

fn copiar_tudo() {
    if let Ok(b) = visivel() {
        let t: Vec<&str> = b.iter().map(|(_, t)| t.as_str()).collect();
        clipboard_set_text(wnd(), &t.join("\r\n"));
    }
}

fn aumentar(d: i8) {
    a().escala = (a().escala + d as f32 * 0.15).clamp(0.8, 1.6);
    salvar();
    invalidate();
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                field_close();
                on_size(l);
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                on_dpi(w_, l);
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                invalidate();
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let mm = &mut *(l.0 as *mut MINMAXINFO);
                let s_ = sc();
                mm.ptMinTrackSize = POINT { x: (680.0 * s_) as i32, y: (360.0 * s_) as i32 };
                return LRESULT(0);
            }
            WM_CTLCOLOREDIT => {
                return field_colors(comum::windows::Win32::Graphics::Gdi::HDC(w_.0 as *mut _), if dark() { colorref(44, 44, 46) } else { colorref(250, 250, 251) });
            }
            WM_FIELDLOST => {
                let fh = app2d::s().field.h;
                if !fh.0.is_null() && GetFocus() != fh {
                    field_close();
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                if w_.0 == TIMER_DIGITACAO {
                    if let Some(t) = texto_do_campo() {
                        if t != a().digitado {
                            a().digitado = t.clone();
                            sugerir(t);
                        }
                    }
                }
                return LRESULT(0);
            }
            WM_RESPOSTA => {
                let (fonte, pedido, r) = *Box::from_raw(l.0 as *mut Resposta);
                if pedido == PEDIDO.load(Ordering::SeqCst) {
                    a().conteudo[fonte] = Some(r);
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_SUGESTOES => {
                let v = *Box::from_raw(l.0 as *mut Vec<String>);
                if w_.0 as u32 == PEDIDO_SUG.load(Ordering::SeqCst) && !a().digitado.is_empty() {
                    a().sugestoes = v;
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let mx = (a().altura - (size().height - BARRA - FAIXA)).max(0.0);
                a().scroll = (a().scroll - wheel_delta(w_) / 120.0 * 60.0).clamp(0.0, mx);
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let s_ = sc();
                a().sobre_palavra = palavra_no_ponto(get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_).is_some();
            }
            WM_SETCURSOR => {
                if a().sobre_palavra && (l.0 & 0xFFFF) as u32 == HTCLIENT {
                    if let Ok(c) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(c);
                        return LRESULT(1);
                    }
                }
            }
            WM_LBUTTONDOWN => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).map(|(k, _)| *k);
                let lista = if a().sugestoes.is_empty() { a().recentes.clone() } else { a().sugestoes.clone() };
                if !app2d::s().field.h.0.is_null() {
                    field_close();
                }
                match alvo {
                    Some(Alvo::Busca) => abrir_campo(),
                    Some(Alvo::Voltar) => navegar(-1),
                    Some(Alvo::Avancar) => navegar(1),
                    Some(Alvo::Aba(i)) => {
                        a().aba = i;
                        a().scroll = 0.0;
                        carregar_aba();
                    }
                    Some(Alvo::Item(i)) => {
                        if let Some(p) = lista.get(i) {
                            procurar(p);
                        }
                    }
                    Some(Alvo::Texto(d)) => aumentar(d),
                    None => {
                        if let Some(p) = palavra_no_ponto(x, y) {
                            procurar(&p);
                        }
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if ctrl && (k == 'F' as u16 || k == 'L' as u16) {
                    abrir_campo();
                } else if ctrl && (k == VK_OEM_PLUS.0 || k == VK_ADD.0) {
                    aumentar(1);
                } else if ctrl && (k == VK_OEM_MINUS.0 || k == VK_SUBTRACT.0) {
                    aumentar(-1);
                } else if ctrl && k == 'C' as u16 {
                    copiar_tudo();
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if (ctrl && k == VK_OEM_4.0) || (key_down(VK_MENU.0) && k == VK_LEFT.0) {
                    navegar(-1);
                } else if ctrl && k == VK_OEM_6.0 {
                    navegar(1);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w_, l)
    }
}

fn main() {
    if !app2d::init() {
        std::process::exit(1);
    }
    *A.get() = Some(App { escala: 1.0, ..Default::default() });
    for l in read_lines(&data_path("dicionario.txt")) {
        if let Some(v) = l.strip_prefix("#tam=") {
            a().escala = v.parse().unwrap_or(1.0f32).clamp(0.8, 1.6);
        } else if !l.trim().is_empty() && a().recentes.len() < 50 {
            a().recentes.push(l);
        }
    }
    if modo_foto() {
        a().recentes.clear();
    }
    set_bar_wanted(BARRA);
    let Some(h) = create_main("WacOSDictionaryJanela", &tr("Dicionário"), proc_, 860, 600) else { std::process::exit(1) };
    show(h, SW_SHOWNORMAL);
    match std::env::args().nth(1).filter(|x| !x.starts_with("--")) {
        Some(p) => procurar(&p),
        None => {
            if !modo_foto() {
                abrir_campo();
            }
        }
    }
    foto_aguardar(|| !a().palavra.is_empty() && fontes_da_aba(a().aba).any(|f| a().conteudo[f].is_none()));
    std::process::exit(run());
}
