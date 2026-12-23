//! Freeform (o quadro branco do macOS): quadros infinitos com caneta, marca-texto, borracha, notas adesivas,
//! formas, linhas, textos e imagens; zoom e rolagem, desfazer e exportar PNG. Cada quadro é um JSON em
//! %APPDATA%\Shell\freeform, gravado sozinho; as imagens são copiadas para freeform\img.
//!
//!   WacOSFreeform [--foto saida.png]
#![windows_subsystem = "windows"]

mod desenho;
mod exportar;
mod quadro;
#[cfg(test)]
mod testes;

use std::path::PathBuf;

use comum::app2d::{self, *};
use comum::windows::core::{w, PCWSTR};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::{DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, SHFileOperationW, SetWindowSubclass, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, HDROP, SHFILEOPSTRUCTW};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use desenho::{papel, tinta, Imagens, TAMANHO_TEXTO, TINTAS};
use quadro::{junta_ponto, Forma, Historia, Item, Quadro};

const BARRA: f32 = 52.0;
const LADO: f32 = 220.0;
const LINHA: f32 = 48.0;
const TIMER_GRAVAR: usize = 1;
const WM_FIELDLOST: u32 = WM_APP + 77;
const WM_FIMTEXTO: u32 = WM_APP + 9;
const EN_KILLFOCUS_: u32 = 0x0200;

#[derive(Clone, Copy, PartialEq)]
enum Ferramenta {
    Selecionar,
    Caneta,
    Marcador,
    Borracha,
    Nota,
    Forma(Forma),
    Texto,
}

#[derive(Clone, Copy, PartialEq)]
enum Alvo {
    Quadro(usize),
    NovoQuadro,
    Ferramenta(u8),
    Formas,
    Imagem,
    Cor,
    Desfazer,
    Refazer,
    Exportar,
    Menos,
    Mais,
    Zoom,
}

#[derive(Clone, Copy)]
enum Arrasto {
    Nada,
    Traco,
    Mover((f32, f32)),
    Redimensionar,
    Rolar((f32, f32)),
    NovaForma,
    Apagar,
}

struct Aba {
    id: String,
    q: Quadro,
    zoom: f32,
    dx: f32,
    dy: f32,
    historia: Historia,
    suja: bool,
}

struct Edicao {
    h: HWND,
    item: usize,
    fonte: HFONT,
}

struct App {
    abas: Vec<Aba>,
    atual: usize,
    ferramenta: Ferramenta,
    forma: Forma,
    cor: u8,
    selecao: Option<usize>,
    arrasto: Arrasto,
    edicao: Option<Edicao>,
    copiado: Option<Item>,
    imagens: Imagens,
    hits: Vec<(Alvo, RectF)>,
    lista_scroll: f32,
    pincel_campo: HBRUSH,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}
fn aba() -> &'static mut Aba {
    let i = a().atual;
    &mut a().abas[i]
}

fn pasta() -> PathBuf {
    data_path("freeform")
}
fn pasta_imagens() -> PathBuf {
    pasta().join("img")
}

fn novo_id() -> String {
    format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0))
}

fn nova_aba(id: String, q: Quadro) -> Aba {
    Aba { id, q, zoom: 1.0, dx: LADO + 40.0, dy: BARRA + 40.0, historia: Historia::default(), suja: false }
}

fn carregar() -> Vec<Aba> {
    let mut v: Vec<Aba> = std::fs::read_dir(pasta())
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let p = e.path();
                    if p.extension()? != "json" {
                        return None;
                    }
                    // um arquivo que não se lê fica como está no disco (não é sobrescrito)
                    let q = Quadro::ler(&std::fs::read_to_string(&p).ok()?)?;
                    Some(nova_aba(p.file_stem()?.to_string_lossy().into_owned(), q))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|a| std::cmp::Reverse(a.q.alterado));
    v
}

fn gravar() {
    if modo_foto() {
        return;
    }
    let dir = pasta();
    let _ = std::fs::create_dir_all(&dir);
    for x in a().abas.iter_mut().filter(|x| x.suja) {
        if comum::ajustes::gravar_texto_atomico_sem_trava(&dir.join(format!("{}.json", x.id)), x.q.escrever().as_bytes()).is_ok() {
            x.suja = false;
        }
    }
}

/// o quadro atual mudou: grava daqui a pouco
fn mudou() {
    aba().suja = true;
    aba().q.alterado = agora_unix();
    unsafe {
        SetTimer(wnd(), TIMER_GRAVAR, 700, None);
    }
}
/// guarda o estado para o desfazer, antes de mudar
fn antes() {
    let x = aba();
    x.historia.guardar(&x.q.itens);
}

fn titulo_de(q: &Quadro) -> String {
    if q.titulo.is_empty() {
        tr("Quadro sem Título")
    } else {
        q.titulo.clone()
    }
}

fn novo_quadro() {
    fim_texto();
    gravar();
    a().abas.insert(0, nova_aba(novo_id(), Quadro { alterado: agora_unix(), ..Default::default() }));
    a().atual = 0;
    a().selecao = None;
    a().lista_scroll = 0.0;
    mudou();
    invalidate();
}

fn trocar_quadro(i: usize) {
    if i >= a().abas.len() || i == a().atual {
        return;
    }
    fim_texto();
    a().atual = i;
    a().selecao = None;
    a().imagens.limpar();
}

fn para_a_lixeira(p: &std::path::Path) {
    let mut de: Vec<u16> = w(&p.to_string_lossy());
    de.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(de.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16, ..Default::default() };
    unsafe {
        let _ = SHFileOperationW(&mut op);
    }
}

fn apagar_quadro(i: usize) {
    let Some(x) = a().abas.get(i) else { return };
    let t = cf!(tr("Apagar o quadro “%s”? Ele vai para a Lixeira."), titulo_de(&x.q));
    if !x.q.itens.is_empty() && message_box(&t, &tr("Freeform"), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    fim_texto();
    let id = a().abas.remove(i).id;
    // apagar um quadro acima do atual não troca o que está na tela
    if i < a().atual {
        a().atual -= 1;
    }
    if !modo_foto() {
        para_a_lixeira(&pasta().join(format!("{id}.json")));
    }
    if a().abas.is_empty() {
        novo_quadro();
    } else {
        a().atual = a().atual.min(a().abas.len() - 1);
    }
    a().selecao = None;
}

fn renomear(i: usize, r: RectF) {
    let Some(x) = a().abas.get(i) else { return };
    let id = x.id.clone();
    field_open(rf(r.left + 8.0, r.top + 4.0, r.right - 6.0, r.top + 26.0), &titulo_de(&x.q), 13.0, true, move |t, key| {
        if key == VK_ESCAPE.0 as i32 {
            return;
        }
        if let Some(x) = a().abas.iter_mut().find(|x| x.id == id) {
            x.q.titulo = t.trim().to_string();
            x.suja = true;
            unsafe {
                SetTimer(wnd(), TIMER_GRAVAR, 200, None);
            }
        }
    });
}

// ---------------------------------------------------------------- coordenadas
fn no_quadro(x: f32, y: f32) -> (f32, f32) {
    let b = aba();
    ((x - b.dx) / b.zoom, (y - b.dy) / b.zoom)
}
fn na_tela(p: (f32, f32)) -> (f32, f32) {
    let b = aba();
    (p.0 * b.zoom + b.dx, p.1 * b.zoom + b.dy)
}
fn centro_da_tela() -> (f32, f32) {
    let s = size();
    no_quadro((LADO + s.width) / 2.0, (BARRA + s.height) / 2.0)
}
fn dar_zoom(novo: f32, x: f32, y: f32) {
    let novo = novo.clamp(0.1, 6.0);
    let p = no_quadro(x, y);
    let b = aba();
    b.zoom = novo;
    b.dx = x - p.0 * novo;
    b.dy = y - p.1 * novo;
    posicionar_campo();
}
fn zoom_no_meio(novo: f32) {
    let s = size();
    dar_zoom(novo, (LADO + s.width) / 2.0, (BARRA + s.height) / 2.0);
}

// ---------------------------------------------------------------- texto (um EDIT de várias linhas por cima)
fn retangulo_do_campo(i: &Item) -> RECT {
    let c = i.caixa();
    let (x0, y0) = na_tela((c.0, c.1));
    let (x1, y1) = na_tela((c.2, c.3));
    let m = match i {
        Item::Texto { .. } => 0.0,
        _ => 10.0 * aba().zoom,
    };
    let s_ = sc();
    RECT { left: ((x0 + m) * s_) as i32, top: ((y0 + m) * s_) as i32, right: ((x1 - m) * s_) as i32, bottom: ((y1 - m) * s_) as i32 }
}

fn posicionar_campo() {
    let Some(e) = &a().edicao else { return };
    let Some(i) = aba().q.itens.get(e.item) else { return };
    let r = retangulo_do_campo(i);
    unsafe {
        let _ = SetWindowPos(e.h, None, r.left, r.top.max((BARRA * sc()) as i32), (r.right - r.left).max(20), (r.bottom - r.top).max(20), SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

extern "system" fn sub_campo(h: HWND, m: u32, w_: WPARAM, l: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_KEYDOWN && w_.0 == VK_ESCAPE.0 as usize {
            let _ = PostMessageW(wnd(), WM_FIMTEXTO, WPARAM(0), LPARAM(0));
            return LRESULT(0);
        }
        if m == WM_CHAR && w_.0 == 27 {
            return LRESULT(0);
        }
        // Ctrl+A seleciona tudo (o EDIT de várias linhas não faz sozinho)
        if m == WM_CHAR && w_.0 == 1 {
            SendMessageW(h, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
            return LRESULT(0);
        }
        DefSubclassProc(h, m, w_, l)
    }
}

fn editar_texto(i: usize) {
    fim_texto();
    let Some(it) = aba().q.itens.get(i).cloned() else { return };
    let Some(t) = it.texto() else { return };
    let t = wz(&t.replace('\n', "\r\n"));
    let r = retangulo_do_campo(&it);
    let s_ = sc();
    unsafe {
        let familia = wz(&family());
        let fonte = CreateFontW(-((TAMANHO_TEXTO * aba().zoom * s_).round() as i32), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET.0 as u32, 0, 0, CLEARTYPE_QUALITY.0 as u32, 0, pc(&familia));
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let centro = if matches!(it, Item::Forma { .. }) { ES_CENTER } else { 0 };
        let estilo = WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | centro) as u32);
        let Ok(h) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("EDIT"), pc(&t), estilo, r.left, r.top, (r.right - r.left).max(20), (r.bottom - r.top).max(20), wnd(), None, inst, None) else {
            let _ = DeleteObject(fonte);
            return;
        };
        SendMessageW(h, WM_SETFONT, WPARAM(fonte.0 as usize), LPARAM(1));
        let _ = SetWindowSubclass(h, Some(sub_campo), 1, 0);
        a().edicao = Some(Edicao { h, item: i, fonte });
        a().selecao = Some(i);
        let fim = GetWindowTextLengthW(h) as usize;
        SendMessageW(h, 0x00B1 /* EM_SETSEL */, WPARAM(fim), LPARAM(fim as isize));
        let _ = SetFocus(h);
    }
}

/// grava o texto do campo no item e fecha o campo
fn fim_texto() {
    let Some(e) = a().edicao.take() else { return };
    let mut t = unsafe {
        let n = GetWindowTextLengthW(e.h);
        let mut b = vec![0u16; n as usize + 1];
        GetWindowTextW(e.h, &mut b);
        from_w(&b)
    };
    t = t.replace("\r\n", "\n");
    unsafe {
        let _ = DestroyWindow(e.h);
        let _ = DeleteObject(e.fonte);
        let _ = SetFocus(wnd());
    }
    let Some(it) = aba().q.itens.get(e.item) else { return };
    let texto_solto = matches!(it, Item::Texto { .. });
    if it.texto() != Some(t.as_str()) {
        // a caixa de texto nova (ainda vazia) já entrou no desfazer quando foi criada
        if !(texto_solto && it.texto() == Some("")) {
            antes();
        }
        aba().q.itens[e.item].por_texto(t.clone());
        mudou();
    }
    // uma caixa de texto vazia não fica no quadro
    if texto_solto && t.trim().is_empty() {
        aba().q.itens.remove(e.item);
        a().selecao = None;
        mudou();
    }
    invalidate();
}

// ---------------------------------------------------------------- ações
fn inserir(i: Item) -> usize {
    antes();
    aba().q.itens.push(i);
    mudou();
    aba().q.itens.len() - 1
}

fn apagar_selecao() {
    let Some(i) = a().selecao.take().filter(|&i| i < aba().q.itens.len()) else { return };
    antes();
    aba().q.itens.remove(i);
    mudou();
}

fn colar(mut i: Item) {
    i.mover(20.0, 20.0);
    a().copiado = Some(i.clone());
    a().selecao = Some(inserir(i));
    a().ferramenta = Ferramenta::Selecionar;
}

fn desfazer(refazer: bool) {
    fim_texto();
    // no meio de um arrasto, o resto do movimento iria para o item errado
    a().arrasto = Arrasto::Nada;
    let x = aba();
    let feito = if refazer { x.historia.refazer(&mut x.q.itens) } else { x.historia.desfazer(&mut x.q.itens) };
    if feito {
        a().selecao = None;
        mudou();
    }
}

fn apagar_em(p: (f32, f32)) {
    let folga = 6.0 / aba().zoom;
    if let Some(i) = aba().q.sob(p, folga) {
        aba().q.itens.remove(i);
        a().selecao = None;
        mudou();
    }
}

/// largura e altura da imagem em pixels
fn tamanho_da_imagem(p: &std::path::Path) -> Option<(f32, f32)> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let n = wz(&p.to_string_lossy());
        let d = wic.CreateDecoderFromFilename(pc(&n), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let (mut l, mut a_) = (0u32, 0u32);
        d.GetFrame(0).ok()?.GetSize(&mut l, &mut a_).ok()?;
        (l > 0 && a_ > 0).then_some((l as f32, a_ as f32))
    }
}

/// copia a imagem para o quadro, centrada em `p`, com no máximo 480 de lado
fn por_imagem(origem: &std::path::Path, p: (f32, f32)) {
    let Some((l, a_)) = tamanho_da_imagem(origem) else {
        message_box(&tr("Não foi possível abrir a imagem"), &tr("Freeform"), MB_OK | MB_ICONWARNING);
        return;
    };
    let ext = origem.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| e.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or_else(|| "img".into());
    let nome = format!("{}.{ext}", novo_id());
    let dir = pasta_imagens();
    if std::fs::create_dir_all(&dir).is_err() || std::fs::copy(origem, dir.join(&nome)).is_err() {
        return;
    }
    let k = (480.0 / l.max(a_)).min(1.0);
    let (l, a_) = (l * k, a_ * k);
    let i = inserir(Item::Imagem { x: p.0 - l / 2.0, y: p.1 - a_ / 2.0, l, a: a_, arquivo: nome });
    a().selecao = Some(i);
    a().ferramenta = Ferramenta::Selecionar;
}

fn escolher_imagem() {
    if let Some(p) = pick_file(false, &[(&tr("Imagens"), "*.png;*.jpg;*.jpeg;*.gif;*.bmp;*.webp;*.tif;*.tiff;*.heic")], None, None) {
        por_imagem(std::path::Path::new(&p), centro_da_tela());
    }
}

fn exportar_png() {
    fim_texto();
    if aba().q.itens.is_empty() {
        message_box(&tr("Este quadro está vazio"), &tr("Freeform"), MB_OK | MB_ICONINFORMATION);
        return;
    }
    let nome: String = titulo_de(&aba().q).chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c)).take(80).collect();
    let Some(destino) = pick_file(true, &[("PNG", "*.png")], Some("png"), Some(&format!("{nome}.png"))) else { return };
    if exportar::png(&aba().q, &pasta_imagens(), &destino).is_err() {
        message_box(&tr("Não foi possível exportar o quadro"), &tr("Freeform"), MB_OK | MB_ICONWARNING);
    }
}

fn menu(itens: &[(usize, String, bool)], p: POINT) -> usize {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        for (id, t, marcado) in itens {
            if *id == 0 {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            } else {
                append_menu(m, if *marcado { MF_CHECKED } else { MF_STRING }, *id, t);
            }
        }
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, wnd(), None).0;
        let _ = DestroyMenu(m);
        r as usize
    }
}
fn ponto_tela(x: f32, y: f32) -> POINT {
    let s_ = sc();
    to_screen(wnd(), (x * s_) as i32, (y * s_) as i32)
}

const FORMAS: [(Forma, &str); 6] = [(Forma::Retangulo, "Retângulo"), (Forma::Arredondado, "Retângulo Arredondado"), (Forma::Elipse, "Elipse"), (Forma::Triangulo, "Triângulo"), (Forma::Linha, "Linha"), (Forma::Seta, "Seta")];

fn menu_formas(r: RectF) {
    let itens: Vec<_> = FORMAS.iter().enumerate().map(|(i, (f, n))| (i + 1, tr(n), *f == a().forma)).collect();
    if let Some((f, _)) = menu(&itens, ponto_tela(r.left, r.bottom + 4.0)).checked_sub(1).and_then(|i| FORMAS.get(i)) {
        a().forma = *f;
        a().ferramenta = Ferramenta::Forma(*f);
    }
}

fn menu_cor(r: RectF) {
    let itens: Vec<_> = TINTAS.iter().enumerate().map(|(i, (n, _))| (i + 1, tr(n), i as u8 == a().cor)).collect();
    if let Some(c) = menu(&itens, ponto_tela(r.left, r.bottom + 4.0)).checked_sub(1) {
        a().cor = c as u8;
        if let Some(i) = a().selecao.filter(|&i| i < aba().q.itens.len()) {
            antes();
            aba().q.itens[i].por_cor(c as u8);
            mudou();
        }
    }
}

// ---------------------------------------------------------------- desenho da janela
fn icone(k: u8, c: Ponto, cor: Cor, destaque: Cor) {
    match k {
        0 => polyline(&[pt(c.x - 5.0, c.y - 8.0), pt(c.x - 5.0, c.y + 6.0), pt(c.x - 1.5, c.y + 2.5), pt(c.x + 1.0, c.y + 8.0), pt(c.x + 3.5, c.y + 7.0), pt(c.x + 1.0, c.y + 1.5), pt(c.x + 6.0, c.y + 1.5)], cor, 1.5, true),
        1 => {
            polyline(&[pt(c.x - 8.0, c.y + 8.0), pt(c.x - 6.0, c.y + 2.0), pt(c.x + 4.0, c.y - 8.0), pt(c.x + 8.0, c.y - 4.0), pt(c.x - 2.0, c.y + 6.0)], cor, 1.5, true);
            line(pt(c.x + 1.0, c.y - 5.0), pt(c.x + 5.0, c.y - 1.0), cor, 1.5);
        }
        2 => {
            polyline(&[pt(c.x - 6.0, c.y + 2.0), pt(c.x + 2.0, c.y - 8.0), pt(c.x + 8.0, c.y - 3.0), pt(c.x, c.y + 6.0)], cor, 1.5, true);
            fill(rf(c.x - 8.0, c.y + 7.0, c.x + 6.0, c.y + 10.0), destaque, 1.5);
        }
        3 => {
            polyline(&[pt(c.x - 8.0, c.y + 2.0), pt(c.x + 1.0, c.y - 7.0), pt(c.x + 8.0, c.y), pt(c.x - 1.0, c.y + 8.0), pt(c.x - 5.0, c.y + 8.0)], cor, 1.5, true);
            line(pt(c.x - 4.0, c.y - 2.0), pt(c.x + 3.0, c.y + 5.0), cor, 1.5);
        }
        4 => {
            polyline(&[pt(c.x - 8.0, c.y - 8.0), pt(c.x + 8.0, c.y - 8.0), pt(c.x + 8.0, c.y + 3.0), pt(c.x + 3.0, c.y + 8.0), pt(c.x - 8.0, c.y + 8.0)], cor, 1.5, true);
            polyline(&[pt(c.x + 8.0, c.y + 3.0), pt(c.x + 3.0, c.y + 3.0), pt(c.x + 3.0, c.y + 8.0)], cor, 1.5, false);
        }
        5 => {
            stroke_rect(rf(c.x - 8.0, c.y - 8.0, c.x + 3.0, c.y + 3.0), cor, 2.0, 1.5);
            circle(pt(c.x + 3.0, c.y + 3.0), 6.0, cor, false, 1.5);
        }
        6 => {
            line(pt(c.x - 7.0, c.y - 7.0), pt(c.x + 7.0, c.y - 7.0), cor, 2.0);
            line(pt(c.x, c.y - 7.0), pt(c.x, c.y + 8.0), cor, 2.0);
        }
        7 => {
            stroke_rect(rf(c.x - 9.0, c.y - 7.0, c.x + 9.0, c.y + 7.0), cor, 3.0, 1.5);
            circle(pt(c.x - 3.5, c.y - 2.0), 1.8, cor, true, 0.0);
            polyline(&[pt(c.x - 7.0, c.y + 5.0), pt(c.x + 1.0, c.y - 1.0), pt(c.x + 8.0, c.y + 5.0)], cor, 1.5, false);
        }
        8 | 9 => {
            let s = if k == 8 { 1.0 } else { -1.0 };
            polyline(&[pt(c.x - 3.0 * s, c.y - 7.0), pt(c.x - 8.0 * s, c.y - 2.0), pt(c.x - 3.0 * s, c.y + 3.0)], cor, 1.6, false);
            polyline(&[pt(c.x - 8.0 * s, c.y - 2.0), pt(c.x + 2.0 * s, c.y - 2.0), pt(c.x + 7.0 * s, c.y + 2.0), pt(c.x + 5.0 * s, c.y + 7.0)], cor, 1.6, false);
        }
        _ => {
            // compartilhar: a caixa aberta com a seta para cima
            polyline(&[pt(c.x - 3.0, c.y - 2.0), pt(c.x - 7.0, c.y - 2.0), pt(c.x - 7.0, c.y + 9.0), pt(c.x + 7.0, c.y + 9.0), pt(c.x + 7.0, c.y - 2.0), pt(c.x + 3.0, c.y - 2.0)], cor, 1.5, false);
            line(pt(c.x, c.y + 3.0), pt(c.x, c.y - 9.0), cor, 1.5);
            polyline(&[pt(c.x - 3.5, c.y - 5.5), pt(c.x, c.y - 9.0), pt(c.x + 3.5, c.y - 5.5)], cor, 1.5, false);
        }
    }
}

fn barra_de_ferramentas(largura: f32, escuro: bool, tinta_ui: Cor, cinza: Cor) {
    let azul = rgb(0, 122, 255, 1.0);
    let ferramenta = a().ferramenta;
    let x1 = largura - if bar() > 0.0 && comum::semaforo::direita() { 84.0 } else { 0.0 } - 12.0;
    const L: f32 = 34.0;
    // (alvo, ícone; 255 = a cor)
    let botoes: [(Alvo, u8); 12] = [
        (Alvo::Ferramenta(0), 0),
        (Alvo::Ferramenta(1), 1),
        (Alvo::Ferramenta(2), 2),
        (Alvo::Ferramenta(3), 3),
        (Alvo::Ferramenta(4), 4),
        (Alvo::Formas, 5),
        (Alvo::Ferramenta(6), 6),
        (Alvo::Imagem, 7),
        (Alvo::Cor, 255),
        (Alvo::Desfazer, 8),
        (Alvo::Refazer, 9),
        (Alvo::Exportar, 10),
    ];
    let total = botoes.len() as f32 * L + 20.0;
    let mut x = ((LADO + largura - total) / 2.0).max(LADO + 10.0).min(x1 - total);
    for (alvo, k) in botoes {
        if matches!(alvo, Alvo::Cor | Alvo::Desfazer) {
            x += 10.0;
        }
        let r = rf(x + 1.0, 10.0, x + L - 1.0, 42.0);
        let ativo = match alvo {
            Alvo::Ferramenta(0) => ferramenta == Ferramenta::Selecionar,
            Alvo::Ferramenta(1) => ferramenta == Ferramenta::Caneta,
            Alvo::Ferramenta(2) => ferramenta == Ferramenta::Marcador,
            Alvo::Ferramenta(3) => ferramenta == Ferramenta::Borracha,
            Alvo::Ferramenta(4) => ferramenta == Ferramenta::Nota,
            Alvo::Formas => matches!(ferramenta, Ferramenta::Forma(_)),
            Alvo::Ferramenta(6) => ferramenta == Ferramenta::Texto,
            _ => false,
        };
        if ativo {
            fill(r, Cor { a: 0.18, ..azul }, 8.0);
        }
        let c = pt(x + L / 2.0, 26.0);
        if k == 255 {
            circle(c, 9.0, tinta(a().cor, escuro), true, 0.0);
            circle(c, 9.5, cinza, false, 1.0);
        } else {
            icone(k, c, if ativo { azul } else { tinta_ui }, tinta(a().cor, escuro));
        }
        bar_button(r);
        a().hits.push((alvo, r));
        x += L;
    }
}

fn barra_lateral(altura: f32, escuro: bool, tinta_ui: Cor, cinza: Cor, fio: Cor) {
    fill(rf(0.0, 0.0, LADO, altura), sidebar_color(), 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, altura), fio, 0.0);
    text(&tr("Quadros"), &fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(18.0, BARRA + 6.0, LADO - 40.0, BARRA + 26.0), cinza);
    let mais = rf(LADO - 38.0, BARRA + 4.0, LADO - 12.0, BARRA + 28.0);
    icon_plus(pt(LADO - 25.0, BARRA + 16.0), tinta_ui, 5.5);
    a().hits.push((Alvo::NovoQuadro, mais));
    let topo = BARRA + 34.0;
    push_clip(rf(0.0, topo, LADO, altura));
    let mut y = topo - a().lista_scroll;
    for i in 0..a().abas.len() {
        if y + LINHA > topo && y < altura {
            let r = rf(8.0, y, LADO - 8.0, y + LINHA - 2.0);
            if i == a().atual {
                fill(r, if escuro { rgb(255, 255, 255, 0.12) } else { rgb(0, 0, 0, 0.08) }, 8.0);
            }
            let q = &a().abas[i].q;
            text(&titulo_de(q), &fmt_w(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(r.left + 10.0, y + 6.0, r.right - 8.0, y + 25.0), tinta_ui);
            let quando = idioma::date(&from_min(q.alterado / 60), idioma::D_SHORT);
            text(&quando, &fmt(11.0), rf(r.left + 10.0, y + 25.0, r.right - 8.0, y + 42.0), cinza);
            a().hits.push((Alvo::Quadro(i), rf(r.left, r.top.max(topo), r.right, r.bottom)));
        }
        y += LINHA;
    }
    pop_clip();
    let inicio = if bar() > 0.0 { 92.0 } else { 16.0 };
    text("Freeform", &fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD), rf(inicio, 0.0, LADO - 8.0, BARRA), tinta_ui);
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    let escuro = dark();
    let sz = size();
    let tinta_ui = if escuro { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if escuro { rgb(152, 152, 157, 1.0) } else { rgb(120, 120, 128, 1.0) };
    let fio = if escuro { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) };
    let fundo = if escuro { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) };
    clear(fundo);

    let (zoom, dx, dy) = (aba().zoom, aba().dx, aba().dy);
    push_clip(rf(LADO, BARRA, sz.width, sz.height));
    // a grade de pontos acompanha o quadro
    let passo = 24.0 * zoom;
    if passo >= 9.0 {
        let ponto = if escuro { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.11) };
        let mut x = LADO + (dx - LADO).rem_euclid(passo);
        while x < sz.width {
            let mut y = BARRA + (dy - BARRA).rem_euclid(passo);
            while y < sz.height {
                fill(rf(x - 0.75, y - 0.75, x + 0.75, y + 0.75), ponto, 0.0);
                y += passo;
            }
            x += passo;
        }
    }
    desenho::transformar(zoom, dx, dy);
    let editado = a().edicao.as_ref().map(|e| e.item);
    let pasta_img = pasta_imagens();
    let i_atual = a().atual;
    for (i, it) in a().abas[i_atual].q.itens.iter().enumerate() {
        desenho::item(it, &pasta_img, &mut a().imagens, escuro, editado == Some(i));
    }
    desenho::sem_transformar();
    if let Some(it) = a().selecao.and_then(|i| a().abas[i_atual].q.itens.get(i)) {
        if a().ferramenta == Ferramenta::Selecionar {
            let c = it.caixa();
            let (x0, y0) = na_tela((c.0, c.1));
            let (x1, y1) = na_tela((c.2, c.3));
            let azul = rgb(0, 122, 255, 1.0);
            stroke_rect(rf(x0 - 4.0, y0 - 4.0, x1 + 4.0, y1 + 4.0), azul, 3.0, 1.2);
            let h = alca(it);
            circle(pt(h.0, h.1), 5.5, rgb(255, 255, 255, 1.0), true, 0.0);
            circle(pt(h.0, h.1), 5.5, azul, false, 1.5);
        }
    }
    if a().abas[i_atual].q.itens.is_empty() {
        let f = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
        let m = (BARRA + sz.height) / 2.0;
        text(&tr("Escolha uma ferramenta acima ou arraste uma imagem para cá"), &f, rf(LADO, m - 12.0, sz.width, m + 12.0), cinza);
    }
    // o zoom no canto
    let caixa = rf(sz.width - 150.0, sz.height - 44.0, sz.width - 14.0, sz.height - 14.0);
    fill(caixa, if escuro { rgb(55, 55, 58, 0.95) } else { rgb(242, 242, 245, 0.95) }, 15.0);
    let f = fmt_wa(12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let menos = rf(caixa.left, caixa.top, caixa.left + 34.0, caixa.bottom);
    let meio = rf(menos.right, caixa.top, caixa.right - 34.0, caixa.bottom);
    let mais = rf(meio.right, caixa.top, caixa.right, caixa.bottom);
    text("−", &f, menos, tinta_ui);
    text(&format!("{}%", (zoom * 100.0).round()), &f, meio, tinta_ui);
    text("+", &f, mais, tinta_ui);
    a().hits.extend([(Alvo::Menos, menos), (Alvo::Zoom, meio), (Alvo::Mais, mais)]);
    pop_clip();

    fill(rf(LADO, 0.0, sz.width, BARRA), if escuro { rgb(38, 38, 40, 1.0) } else { rgb(250, 250, 250, 1.0) }, 0.0);
    fill(rf(LADO, BARRA - 0.5, sz.width, BARRA), fio, 0.0);
    barra_de_ferramentas(sz.width, escuro, tinta_ui, cinza);
    barra_lateral(sz.height, escuro, tinta_ui, cinza, fio);
    end_paint();
}

/// onde fica a alça de redimensionar (na tela)
fn alca(it: &Item) -> (f32, f32) {
    match it {
        Item::Forma { forma, x, y, l, a, .. } if forma.e_linha() => na_tela((x + l, y + a)),
        _ => {
            let c = it.caixa();
            let (x, y) = na_tela((c.2, c.3));
            (x + 4.0, y + 4.0)
        }
    }
}

// ---------------------------------------------------------------- ponteiro
fn apertou(h: HWND, x: f32, y: f32) {
    let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied();
    if !app2d::s().field.h.0.is_null() {
        field_close();
    }
    let editava = a().edicao.is_some();
    fim_texto();
    if let Some((alvo, r)) = alvo {
        clicar(alvo, r);
        return;
    }
    if x < LADO || y < BARRA {
        return;
    }
    unsafe {
        let _ = SetFocus(h);
        SetCapture(h);
    }
    if key_down(VK_SPACE.0) {
        a().arrasto = Arrasto::Rolar((x, y));
        return;
    }
    let p = no_quadro(x, y);
    let zoom = aba().zoom;
    match a().ferramenta {
        Ferramenta::Selecionar => {
            let na_alca = a().selecao.and_then(|i| aba().q.itens.get(i)).map(alca).is_some_and(|c| (c.0 - x).hypot(c.1 - y) <= 9.0);
            if na_alca {
                antes();
                a().arrasto = Arrasto::Redimensionar;
                return;
            }
            a().selecao = aba().q.sob(p, 5.0 / zoom);
            if a().selecao.is_some() {
                antes();
                a().arrasto = Arrasto::Mover(p);
            } else {
                // arrastar o fundo rola o quadro
                a().arrasto = Arrasto::Rolar((x, y));
            }
        }
        Ferramenta::Caneta | Ferramenta::Marcador => {
            let marcador = a().ferramenta == Ferramenta::Marcador;
            let cor = a().cor;
            // o marca-texto preto taparia: usa o amarelo
            let cor = if marcador && cor == 0 { 3 } else { cor };
            inserir(Item::Traco { pontos: vec![p], cor, largura: if marcador { 18.0 } else { 3.0 }, marcador });
            a().arrasto = Arrasto::Traco;
        }
        Ferramenta::Borracha => {
            antes();
            apagar_em(p);
            a().arrasto = Arrasto::Apagar;
        }
        Ferramenta::Nota => {
            unsafe {
                let _ = ReleaseCapture();
            }
            let cor = if a().cor == 0 { 3 } else { a().cor };
            let i = inserir(Item::Nota { x: p.0 - 90.0, y: p.1 - 80.0, l: 180.0, a: 160.0, cor, texto: String::new() });
            a().ferramenta = Ferramenta::Selecionar;
            editar_texto(i);
        }
        Ferramenta::Texto => {
            unsafe {
                let _ = ReleaseCapture();
            }
            // o clique que só fecha outro texto não cria um novo
            if editava {
                return;
            }
            let cor = a().cor;
            let i = inserir(Item::Texto { x: p.0, y: p.1 - 12.0, l: 260.0, a: 80.0, cor, texto: String::new() });
            a().ferramenta = Ferramenta::Selecionar;
            editar_texto(i);
        }
        Ferramenta::Forma(forma) => {
            let cor = a().cor;
            let i = inserir(Item::Forma { forma, x: p.0, y: p.1, l: 0.0, a: 0.0, cor, texto: String::new() });
            a().selecao = Some(i);
            a().arrasto = Arrasto::NovaForma;
        }
    }
}

fn arrastou(x: f32, y: f32) {
    let p = no_quadro(x, y);
    let zoom = aba().zoom;
    match a().arrasto {
        Arrasto::Nada => return,
        Arrasto::Rolar(de) => {
            aba().dx += x - de.0;
            aba().dy += y - de.1;
            a().arrasto = Arrasto::Rolar((x, y));
        }
        Arrasto::Traco => {
            if let Some(Item::Traco { pontos, .. }) = aba().q.itens.last_mut() {
                junta_ponto(pontos, p, 1.2 / zoom);
            }
            mudou();
        }
        Arrasto::Apagar => apagar_em(p),
        Arrasto::Mover(de) => {
            if let Some(i) = a().selecao.filter(|&i| i < aba().q.itens.len()) {
                aba().q.itens[i].mover(p.0 - de.0, p.1 - de.1);
                mudou();
            }
            a().arrasto = Arrasto::Mover(p);
        }
        Arrasto::Redimensionar => {
            if let Some(i) = a().selecao.filter(|&i| i < aba().q.itens.len()) {
                aba().q.itens[i].redimensionar(p);
                mudou();
            }
        }
        Arrasto::NovaForma => {
            if let Some(Item::Forma { x: x0, y: y0, l, a: alt, .. }) = aba().q.itens.last_mut() {
                *l = p.0 - *x0;
                *alt = p.1 - *y0;
            }
            mudou();
        }
    }
    invalidate();
}

fn soltou() {
    let arrasto = std::mem::replace(&mut a().arrasto, Arrasto::Nada);
    if let Arrasto::NovaForma = arrasto {
        // um clique sem arrastar cria a forma num tamanho de fábrica; as caixas ficam de cantos em ordem
        if let Some(Item::Forma { forma, x, y, l, a: alt, .. }) = aba().q.itens.last_mut() {
            if l.abs() < 8.0 && alt.abs() < 8.0 {
                (*l, *alt) = if forma.e_linha() { (140.0, 0.0) } else { (140.0, 100.0) };
            } else if !forma.e_linha() {
                if *l < 0.0 {
                    *x += *l;
                    *l = -*l;
                }
                if *alt < 0.0 {
                    *y += *alt;
                    *alt = -*alt;
                }
            }
            mudou();
        }
        a().ferramenta = Ferramenta::Selecionar;
    }
}

fn clicar(alvo: Alvo, r: RectF) {
    match alvo {
        Alvo::Quadro(i) => trocar_quadro(i),
        Alvo::NovoQuadro => novo_quadro(),
        Alvo::Ferramenta(k) => {
            a().ferramenta = match k {
                1 => Ferramenta::Caneta,
                2 => Ferramenta::Marcador,
                3 => Ferramenta::Borracha,
                4 => Ferramenta::Nota,
                6 => Ferramenta::Texto,
                _ => Ferramenta::Selecionar,
            };
            if a().ferramenta != Ferramenta::Selecionar {
                a().selecao = None;
            }
        }
        Alvo::Formas => menu_formas(r),
        Alvo::Imagem => escolher_imagem(),
        Alvo::Cor => menu_cor(r),
        Alvo::Desfazer => desfazer(false),
        Alvo::Refazer => desfazer(true),
        Alvo::Exportar => exportar_png(),
        Alvo::Menos => zoom_no_meio(aba().zoom / 1.25),
        Alvo::Mais => zoom_no_meio(aba().zoom * 1.25),
        Alvo::Zoom => zoom_no_meio(1.0),
    }
}

fn menu_contexto(h: HWND, x: f32, y: f32, tela: POINT) {
    let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied();
    if let Some((Alvo::Quadro(i), r)) = alvo {
        let itens = vec![(1, tr("Renomear"), false), (2, tr("Duplicar"), false), (0, String::new(), false), (3, tr("Apagar Quadro"), false)];
        match menu(&itens, tela) {
            1 => renomear(i, r),
            2 => {
                if let Some(x) = a().abas.get(i) {
                    let mut q = x.q.clone();
                    q.titulo = cf!(tr("%s cópia"), titulo_de(&q));
                    q.alterado = agora_unix();
                    a().abas.insert(0, nova_aba(novo_id(), q));
                    a().atual = 0;
                    a().selecao = None;
                    mudou();
                }
            }
            3 => apagar_quadro(i),
            _ => {}
        }
        return;
    }
    if x < LADO || y < BARRA {
        return;
    }
    let p = no_quadro(x, y);
    a().selecao = aba().q.sob(p, 5.0 / aba().zoom);
    a().ferramenta = Ferramenta::Selecionar;
    invalidate();
    let _ = h;
    let itens = match a().selecao {
        Some(_) => vec![(4, tr("Copiar"), false), (5, tr("Duplicar"), false), (6, tr("Trazer para a Frente"), false), (7, tr("Enviar para Trás"), false), (8, tr("Editar Texto"), false), (0, String::new(), false), (9, tr("Apagar"), false)],
        None => vec![(10, tr("Colar"), false), (11, tr("Nova Nota Adesiva"), false), (12, tr("Inserir Imagem…"), false)],
    };
    let r = menu(&itens, tela);
    let sel = a().selecao.filter(|&i| i < aba().q.itens.len());
    match (r, sel) {
        (4, Some(i)) => a().copiado = Some(aba().q.itens[i].clone()),
        (5, Some(i)) => colar(aba().q.itens[i].clone()),
        (6 | 7, Some(i)) => {
            antes();
            let it = aba().q.itens.remove(i);
            let novo = if r == 6 { aba().q.itens.len() } else { 0 };
            aba().q.itens.insert(novo, it);
            a().selecao = Some(novo);
            mudou();
        }
        (8, Some(i)) => editar_texto(i),
        (9, _) => apagar_selecao(),
        (10, _) => {
            if let Some(mut it) = a().copiado.clone() {
                let c = it.caixa();
                it.mover(p.0 - c.0, p.1 - c.1);
                a().selecao = Some(inserir(it));
            }
        }
        (11, _) => {
            let cor = if a().cor == 0 { 3 } else { a().cor };
            let i = inserir(Item::Nota { x: p.0, y: p.1, l: 180.0, a: 160.0, cor, texto: String::new() });
            editar_texto(i);
        }
        (12, _) => escolher_imagem(),
        _ => {}
    }
}

fn tecla(h: HWND, k: u16) {
    let ctrl = key_down(VK_CONTROL.0) && !key_down(VK_MENU.0);
    let shift = key_down(VK_SHIFT.0);
    let sel = a().selecao.filter(|&i| i < aba().q.itens.len());
    if ctrl {
        match k as u8 {
            b'N' => novo_quadro(),
            b'Z' => desfazer(shift),
            b'Y' => desfazer(true),
            b'C' | b'X' => {
                if let Some(i) = sel {
                    a().copiado = Some(aba().q.itens[i].clone());
                    if k as u8 == b'X' {
                        apagar_selecao();
                    }
                }
            }
            b'V' => {
                if let Some(it) = a().copiado.clone() {
                    colar(it);
                }
            }
            b'D' => {
                if let Some(i) = sel {
                    colar(aba().q.itens[i].clone());
                }
            }
            b'E' => exportar_png(),
            b'0' => zoom_no_meio(1.0),
            b'W' => unsafe {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            _ => {
                if k == 0xBB || k == VK_ADD.0 {
                    zoom_no_meio(aba().zoom * 1.25);
                } else if k == 0xBD || k == VK_SUBTRACT.0 {
                    zoom_no_meio(aba().zoom / 1.25);
                }
            }
        }
    } else if k == VK_DELETE.0 || k == VK_BACK.0 {
        apagar_selecao();
    } else if k == VK_ESCAPE.0 {
        a().selecao = None;
        a().ferramenta = Ferramenta::Selecionar;
    } else if k == VK_RETURN.0 {
        if let Some(i) = sel {
            editar_texto(i);
        }
    } else if let Some((dx, dy)) = [(VK_LEFT.0, (-1.0, 0.0)), (VK_RIGHT.0, (1.0, 0.0)), (VK_UP.0, (0.0, -1.0)), (VK_DOWN.0, (0.0, 1.0))].iter().find(|s| s.0 == k).map(|s| s.1) {
        let passo = if shift { 20.0 } else { 2.0 };
        if let Some(i) = sel {
            antes();
            aba().q.itens[i].mover(dx * passo, dy * passo);
            mudou();
        } else {
            aba().dx -= dx * passo * 20.0;
            aba().dy -= dy * passo * 20.0;
        }
    }
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let ponto = || {
            let s_ = sc();
            (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_)
        };
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                field_close();
                on_size(l);
                posicionar_campo();
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                fim_texto();
                a().imagens.limpar();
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
                mm.ptMinTrackSize = POINT { x: (820.0 * s_) as i32, y: (480.0 * s_) as i32 };
                return LRESULT(0);
            }
            WM_CTLCOLOREDIT => {
                let dc = HDC(w_.0 as *mut _);
                let campo_h = HWND(l.0 as *mut _);
                let escuro = dark();
                // o campo de uma nota tem a cor do papel dela
                let (fundo, letra) = match a().edicao.as_ref().filter(|e| e.h == campo_h).and_then(|e| aba().q.itens.get(e.item)) {
                    Some(Item::Nota { cor, .. }) => (papel(*cor), rgb(29, 29, 31, 1.0)),
                    Some(Item::Texto { cor, .. }) => (if escuro { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) }, tinta(*cor, escuro)),
                    Some(_) => (if escuro { rgb(44, 44, 46, 1.0) } else { rgb(250, 250, 251, 1.0) }, tinta(0, escuro)),
                    None => return field_colors(dc, if escuro { colorref(44, 44, 46) } else { colorref(250, 250, 251) }),
                };
                let cr = |c: Cor| colorref((c.r * 255.0) as u8, (c.g * 255.0) as u8, (c.b * 255.0) as u8);
                SetTextColor(dc, cr(letra));
                SetBkColor(dc, cr(fundo));
                if !a().pincel_campo.0.is_null() {
                    let _ = DeleteObject(a().pincel_campo);
                }
                a().pincel_campo = CreateSolidBrush(cr(fundo));
                return LRESULT(a().pincel_campo.0 as isize);
            }
            WM_COMMAND => {
                if hiword(w_.0) == EN_KILLFOCUS_ && a().edicao.as_ref().is_some_and(|e| e.h.0 as isize == l.0) {
                    let _ = PostMessageW(h, WM_FIMTEXTO, WPARAM(1), LPARAM(0));
                }
                return LRESULT(0);
            }
            WM_FIMTEXTO => {
                // se o foco voltou ao campo, continua editando
                if w_.0 == 0 || a().edicao.as_ref().is_some_and(|e| GetFocus() != e.h) {
                    fim_texto();
                }
                return LRESULT(0);
            }
            WM_FIELDLOST => {
                let fh = app2d::s().field.h;
                if !fh.0.is_null() && GetFocus() != fh {
                    field_close();
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                let _ = KillTimer(h, TIMER_GRAVAR);
                gravar();
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let d = HDROP(w_.0 as *mut _);
                let mut onde = POINT::default();
                let _ = DragQueryPoint(d, &mut onde);
                let s_ = sc();
                let mut p = no_quadro(onde.x as f32 / s_, onde.y as f32 / s_);
                let mut v = Vec::new();
                for i in 0..DragQueryFileW(d, u32::MAX, None) {
                    let mut b = [0u16; 1024];
                    let n = DragQueryFileW(d, i, Some(&mut b)) as usize;
                    v.push(PathBuf::from(from_w(&b[..n])));
                }
                DragFinish(d);
                fim_texto();
                for c in v.iter().take(20) {
                    por_imagem(c, p);
                    p = (p.0 + 30.0, p.1 + 30.0);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let p = screen_to_client(h, l);
                let s_ = sc();
                let (x, y) = (p.x as f32 / s_, p.y as f32 / s_);
                let d = wheel_delta(w_) / 120.0;
                if x < LADO {
                    let max = (a().abas.len() as f32 * LINHA - (size().height - BARRA - 34.0)).max(0.0);
                    a().lista_scroll = (a().lista_scroll - d * LINHA).clamp(0.0, max);
                } else if key_down(VK_CONTROL.0) {
                    let z = aba().zoom * 1.15f32.powf(d);
                    dar_zoom(z, x, y);
                } else if m == WM_MOUSEHWHEEL {
                    aba().dx -= d * 60.0;
                } else if key_down(VK_SHIFT.0) {
                    aba().dx += d * 60.0;
                } else {
                    aba().dy += d * 60.0;
                }
                posicionar_campo();
                invalidate();
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ponto();
                apertou(h, x, y);
                invalidate();
                return LRESULT(0);
            }
            WM_LBUTTONDBLCLK => {
                let (x, y) = ponto();
                if let Some((Alvo::Quadro(i), r)) = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied() {
                    renomear(i, r);
                } else if x >= LADO && y >= BARRA && a().ferramenta == Ferramenta::Selecionar {
                    let p = no_quadro(x, y);
                    if let Some(i) = aba().q.sob(p, 5.0 / aba().zoom) {
                        editar_texto(i);
                    }
                } else {
                    apertou(h, x, y);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_MBUTTONDOWN => {
                let (x, y) = ponto();
                if x >= LADO && y >= BARRA {
                    fim_texto();
                    SetCapture(h);
                    a().arrasto = Arrasto::Rolar((x, y));
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                let (x, y) = ponto();
                arrastou(x, y);
                return LRESULT(0);
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                if !matches!(a().arrasto, Arrasto::Nada) {
                    soltou();
                    let _ = ReleaseCapture();
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_CAPTURECHANGED => {
                soltou();
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let (x, y) = ponto();
                fim_texto();
                menu_contexto(h, x, y, to_screen(h, get_x_lparam(l), get_y_lparam(l)));
                invalidate();
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                tecla(h, w_.0 as u16);
                invalidate();
                return LRESULT(0);
            }
            // sair da conta ou desligar: grava o que o temporizador ainda não gravou
            WM_QUERYENDSESSION => {
                fim_texto();
                gravar();
                return LRESULT(1);
            }
            WM_DESTROY => {
                fim_texto();
                gravar();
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
    // um de cada: dois gravariam os mesmos quadros
    if !modo_foto() {
        if let Some(h) = find_window("WacOSFreeformJanela") {
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            return;
        }
    }
    let mut abas = carregar();
    if abas.is_empty() {
        abas.push(nova_aba(novo_id(), Quadro { alterado: agora_unix(), ..Default::default() }));
    }
    *A.get() = Some(App {
        abas,
        atual: 0,
        ferramenta: Ferramenta::Selecionar,
        forma: Forma::Retangulo,
        cor: 0,
        selecao: None,
        arrasto: Arrasto::Nada,
        edicao: None,
        copiado: None,
        imagens: Imagens::default(),
        hits: Vec::new(),
        lista_scroll: 0.0,
        pincel_campo: HBRUSH::default(),
    });
    set_bar_wanted(BARRA);
    let Some(h) = create_main("WacOSFreeformJanela", "Freeform", proc_, 1120, 720) else { std::process::exit(1) };
    unsafe {
        DragAcceptFiles(h, true);
    }
    show(h, SW_SHOWNORMAL);
    std::process::exit(run());
}
