//! Memórias, como no Fotos do Mac: cartões com os passeios, os meses e os anos (memorias.rs escolhe), e a
//! apresentação que passa as fotos devagar, com aproximação e troca suave. Esc sai, Espaço pausa, as setas pulam.

use std::collections::{BTreeSet, HashMap};

use comum::ctxmenu::{self, Item};

use super::memorias::{self, Foto, Tipo};

/// uma memória pronta para mostrar; pelos caminhos, porque a biblioteca muda (apagar uma foto muda as posições)
struct Lembranca {
    tipo: Tipo,
    fotos: Vec<String>,
    capa: String,
}
use super::*;

pub const WM_SLIDE: u32 = WM_APP + 6;
pub const T_SLIDE: usize = 21;
/// quanto cada foto fica, e quanto dura a troca (ms)
const FICA: u64 = 4000;
const TROCA: u64 = 900;

struct Cartao {
    m: usize,
    r: RectF,
}

struct Show {
    titulo: String,
    fotos: Vec<String>,
    k: usize,
    /// quanto a foto de agora já ficou (ms) e a última vez que se contou
    idade: u64,
    visto: u64,
    pausado: bool,
    bmps: HashMap<usize, ID2D1Bitmap>,
    pixels: HashMap<usize, (u32, u32, Vec<u8>)>,
    pedidas: BTreeSet<usize>,
    /// esta apresentação (as fotos de uma anterior que chegarem são jogadas fora)
    vez: u64,
}

#[derive(Default)]
pub struct Estado {
    lista: Vec<Lembranca>,
    cartoes: Vec<Cartao>,
    pub scroll: f32,
    total: f32,
    show: Option<Box<Show>>,
    vez: u64,
}

pub struct Chegou {
    vez: u64,
    k: usize,
    img: Option<(u32, u32, Vec<u8>)>,
}

fn e() -> &'static mut Estado {
    &mut a().lem
}

pub fn tocando() -> bool {
    e().show.is_some()
}

fn data(t: u64) -> (i32, u32, u32) {
    let st = st_local(t);
    (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
}

/// refaz as memórias com o que está na biblioteca (ao abrir a vista e quando a varredura termina)
pub fn montar() {
    let fotos: Vec<Foto> = a()
        .all
        .iter()
        .enumerate()
        .filter(|(_, it)| !it.video && !it.shot)
        .map(|(i, it)| {
            let (ano, mes, dia) = data(it.time);
            Foto { i, ano, mes, dia, favorita: a().fav.contains(&it.path) }
        })
        .collect();
    let lista = memorias::montar(&fotos, data(ft_now()))
        .into_iter()
        .filter_map(|m| Some(Lembranca { tipo: m.tipo, capa: a().all.get(m.capa)?.path.clone(), fotos: m.fotos.iter().filter_map(|&i| a().all.get(i).map(|f| f.path.clone())).collect() }))
        .collect();
    e().lista = lista;
    e().scroll = 0.0;
}

fn dia((ano, mes, dia): (i32, u32, u32), formato: usize) -> String {
    let st = SYSTEMTIME { wYear: ano as u16, wMonth: mes as u16, wDay: dia as u16, ..Default::default() };
    idioma::date(&st, formato)
}

fn titulo(t: Tipo) -> String {
    match t {
        Tipo::NesteDia => tr("Neste Dia"),
        Tipo::Dias(x, y) if x == y => dia(x, idioma::D_LONG),
        Tipo::Dias(x, y) => format!("{} – {}", dia(x, idioma::D_SHORT), dia(y, idioma::D_SHORT)),
        Tipo::Mes(ano, mes) => dia((ano, mes, 1), idioma::D_MONTH_YEAR),
        Tipo::Ano(ano) => ano.to_string(),
    }
}

/// os cartões, na área à direita da barra lateral
pub fn pintar(area: RectF, cinza: Cor) {
    e().cartoes.clear();
    if e().lista.is_empty() {
        let t = if a().scanning { tr("Lendo a biblioteca…") } else { tr("Ainda não há memórias. Elas aparecem quando há fotos de passeios, meses ou anos anteriores.") };
        app2d::text(&t, tf("smallc"), rf(area.left + 40.0, area.top, area.right - 40.0, area.bottom), cinza);
        return;
    }
    let m = 18.0;
    let largura = area.right - area.left - 2.0 * m;
    let cols = ((largura / 340.0).round() as usize).max(1);
    let w_ = (largura - (cols - 1) as f32 * m) / cols as f32;
    let h = w_ * 0.64;
    e().total = e().lista.len().div_ceil(cols) as f32 * (h + m) + m;
    e().scroll = e().scroll.clamp(0.0, (e().total - (area.bottom - area.top)).max(0.0));
    push_clip(area);
    let agora = unsafe { GetTickCount64() };
    for k in 0..e().lista.len() {
        let x = area.left + m + (k % cols) as f32 * (w_ + m);
        let y = area.top + m + (k / cols) as f32 * (h + m) - e().scroll;
        let r = rf(x, y, x + w_, y + h);
        if r.bottom < area.top || r.top > area.bottom {
            continue;
        }
        let (tipo, n, caminho) = {
            let mm = &e().lista[k];
            (mm.tipo, mm.fotos.len(), mm.capa.clone())
        };
        miniatura_cheia(&caminho, r, 12.0, agora);
        // o degradê escuro no pé, para o título aparecer em qualquer foto
        for i in 0..24 {
            let y0 = r.bottom - 84.0 + i as f32 * 3.5;
            fill(rf(r.left, y0, r.right, y0 + 3.5), rgb(0, 0, 0, 0.026 * i as f32), if i == 23 { 6.0 } else { 0.0 });
        }
        app2d::text(&titulo(tipo), tf("head"), rf(r.left + 14.0, r.bottom - 48.0, r.right - 8.0, r.bottom - 24.0), rgb(255, 255, 255, 1.0));
        app2d::text(&cf!(tr("%d Fotos"), n), tf("small"), rf(r.left + 14.0, r.bottom - 24.0, r.right - 8.0, r.bottom - 8.0), rgb(255, 255, 255, 0.85));
        e().cartoes.push(Cartao { m: k, r });
    }
    pop_clip();
}

pub fn rolar(d: f32) {
    e().scroll = (e().scroll + d).max(0.0);
    invalidate();
}

/// o clique num cartão: toca; o direito dá a escolha de ver as fotos
pub fn clique(h: HWND, x: f32, y: f32, direito: bool, tela: POINT) {
    let Some(k) = e().cartoes.iter().find(|c| in_rect(&c.r, x, y)).map(|c| c.m) else { return };
    if !direito {
        tocar(h, k);
        return;
    }
    let items = [Item::new(tr("Reproduzir"), 1), Item::new(tr("Mostrar Fotos"), 2)];
    match ctxmenu::show_items(h, tela, &items) {
        1 => tocar(h, k),
        2 => {
            let Some(mm) = e().lista.get(k) else { return };
            abrir_recorte(titulo(mm.tipo), mm.fotos.clone());
        }
        _ => {}
    }
}

fn tocar(h: HWND, k: usize) {
    let Some(mm) = e().lista.get(k) else { return };
    iniciar(h, titulo(mm.tipo), mm.fotos.clone());
}

pub fn iniciar(h: HWND, titulo: String, fotos: Vec<String>) {
    if fotos.is_empty() {
        return;
    }
    e().vez += 1;
    e().show = Some(Box::new(Show { titulo, fotos, k: 0, idade: 0, visto: unsafe { GetTickCount64() }, pausado: false, bmps: HashMap::new(), pixels: HashMap::new(), pedidas: BTreeSet::new(), vez: e().vez }));
    pedir(h);
    unsafe {
        SetTimer(h, T_SLIDE, 30, None);
    }
    invalidate();
}

pub fn parar(h: HWND) {
    e().show = None;
    unsafe {
        let _ = KillTimer(h, T_SLIDE);
    }
    invalidate();
}

/// decodifica a foto de agora e a próxima (numa thread cada)
fn pedir(h: HWND) {
    let Some(s) = e().show.as_mut() else { return };
    let janela = h.0 as usize;
    // as de trás saem da memória
    let k = s.k;
    s.bmps.retain(|&i, _| i + 1 >= k);
    s.pedidas.retain(|&i| i + 1 >= k);
    for i in [s.k, s.k + 1] {
        if i >= s.fotos.len() || !s.pedidas.insert(i) {
            continue;
        }
        let (p, vez) = (s.fotos[i].clone(), s.vez);
        std::thread::spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let mut img = shell_thumbnail(&p, 1920, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK);
            if let Some((_, _, d)) = &mut img {
                if !d.iter().skip(3).step_by(4).any(|&a| a != 0) {
                    d.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                }
            }
            let ptr = Box::into_raw(Box::new(Chegou { vez, k: i, img }));
            if PostMessageW(HWND(janela as *mut c_void), WM_SLIDE, WPARAM(0), LPARAM(ptr as isize)).is_err() {
                drop(Box::from_raw(ptr));
            }
            CoUninitialize();
        });
    }
}

pub fn chegou(c: Box<Chegou>) {
    let nova_vez = e().vez + 1;
    let Some(s) = e().show.as_mut() else { return };
    if c.vez != s.vez {
        return;
    }
    match c.img {
        Some(img) => {
            s.pixels.insert(c.k, img);
        }
        // uma que não abre sai da apresentação
        None if c.k < s.fotos.len() => {
            s.fotos.remove(c.k);
            s.k = s.k.min(s.fotos.len().saturating_sub(1));
            s.pedidas.clear();
            s.bmps.clear();
            s.pixels.clear();
            // o que ainda está vindo tem as posições de antes
            s.vez = nova_vez;
            e().vez = nova_vez;
        }
        None => {}
    }
}

pub fn relogio(h: HWND) {
    let Some(s) = e().show.as_mut() else { return };
    let agora = unsafe { GetTickCount64() };
    // o relógio só anda com a foto na tela
    if !s.pausado && (s.bmps.contains_key(&s.k) || s.pixels.contains_key(&s.k)) {
        s.idade += agora.saturating_sub(s.visto);
    }
    s.visto = agora;
    if s.fotos.is_empty() || (s.idade >= FICA && s.k + 1 >= s.fotos.len()) {
        parar(h);
        return;
    }
    let pronta = s.bmps.contains_key(&(s.k + 1)) || s.pixels.contains_key(&(s.k + 1));
    if s.idade >= FICA && pronta {
        s.k += 1;
        s.idade = 0;
    }
    pedir(h);
    invalidate();
}

pub fn tecla(h: HWND, k: u16) {
    let Some(s) = e().show.as_mut() else { return };
    if k == VK_ESCAPE.0 {
        parar(h);
    } else if k == VK_SPACE.0 {
        s.pausado = !s.pausado;
        invalidate();
    } else if k == VK_RIGHT.0 && s.k + 1 < s.fotos.len() {
        s.k += 1;
        s.idade = TROCA;
        pedir(h);
        invalidate();
    } else if k == VK_LEFT.0 && s.k > 0 {
        s.k -= 1;
        s.idade = TROCA;
        s.pedidas.remove(&s.k);
        pedir(h);
        invalidate();
    }
}

/// desenha a foto `i` enchendo a janela (ou inteira, quando o formato é muito diferente), mais perto com o tempo
unsafe fn quadro(s: &mut Show, i: usize, sz: D2D_SIZE_F, t: f32, alfa: f32) {
    if let Some((w_, h, px)) = s.pixels.remove(&i) {
        if let Some(b) = bitmap_bgra(app2d::rt(), w_, h, &px) {
            s.bmps.insert(i, b);
        }
    }
    let Some(b) = s.bmps.get(&i) else { return };
    let bs = b.GetSize();
    let (cheio, inteiro) = ((sz.width / bs.width).max(sz.height / bs.height), (sz.width / bs.width).min(sz.height / bs.height));
    let base = if inteiro / cheio > 0.7 { cheio } else { inteiro };
    // uma sim, outra não: aproximando ou afastando
    let t = t.clamp(0.0, 1.2);
    let k = base * if i % 2 == 0 { 1.0 + 0.10 * t } else { 1.12 - 0.10 * t };
    let (w_, h) = (bs.width * k, bs.height * k);
    let desvio = (t - 0.5) * 24.0 * if i % 4 < 2 { 1.0 } else { -1.0 };
    let (cx, cy) = (sz.width / 2.0 + if w_ > sz.width + 24.0 { desvio } else { 0.0 }, sz.height / 2.0);
    let r = rf(cx - w_ / 2.0, cy - h / 2.0, cx + w_ / 2.0, cy + h / 2.0);
    app2d::rt().DrawBitmap(b, Some(&r), alfa, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
}

pub fn pintar_show(sz: D2D_SIZE_F) {
    clear(rgb(0, 0, 0, 1.0));
    let Some(s) = e().show.as_mut() else { return };
    let (k, idade) = (s.k, s.idade);
    let t = idade as f32 / FICA as f32;
    unsafe {
        if k > 0 && idade < TROCA {
            quadro(s, k - 1, sz, 1.0 + t, 1.0);
            quadro(s, k, sz, t, idade as f32 / TROCA as f32);
        } else {
            quadro(s, k, sz, t, 1.0);
        }
    }
    if k == 0 && idade < 3000 {
        let alfa = ((3000 - idade) as f32 / 600.0).min(1.0);
        fill(rf(0.0, sz.height - 130.0, sz.width, sz.height), rgb(0, 0, 0, 0.35 * alfa), 0.0);
        app2d::text(&s.titulo, tf("titulao"), rf(32.0, sz.height - 100.0, sz.width - 32.0, sz.height - 40.0), rgb(255, 255, 255, alfa));
    }
    if s.pausado {
        app2d::text(&tr("Em pausa"), tf("smallc"), rf(0.0, 16.0, sz.width, 40.0), rgb(255, 255, 255, 0.8));
    }
    app2d::text(&format!("{} / {}", k + 1, s.fotos.len()), tf("small"), rf(16.0, 16.0, 200.0, 36.0), rgb(255, 255, 255, 0.6));
}
