//! Livros (o Books do macOS): a biblioteca de EPUBs e PDFs, com capas e o quanto de cada um já foi lido, e o
//! leitor em páginas com sumário, tamanho da letra e os temas branco, sépia e escuro. O EPUB é extraído para
//! %LOCALAPPDATA%\WacOS\Books (o original não é tocado); a lista e o lugar de leitura ficam em
//! %APPDATA%\Shell\livros.txt. Livros protegidos por DRM não abrem.
//!
//!   WacOSBooks [livro.epub|livro.pdf] [--foto saida.png]
#![windows_subsystem = "windows"]

mod biblioteca;
mod epub;
mod leitor;
#[cfg(test)]
mod testes;

use std::path::{Path, PathBuf};

use biblioteca::{Biblioteca, Obra, LETRA_MAX, LETRA_MIN};
use comum::app2d::{self, *};
use comum::capas::Capas;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::System::DataExchange::COPYDATASTRUCT;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const BARRA: f32 = 52.0;
const PE: f32 = 30.0;
const MARGEM: f32 = 52.0;
const WM_IMPORTADO: u32 = WM_APP + 5;
const WM_AVISO: u32 = WM_APP + 6;
const CLASSE: &str = "WacOSBooksJanela";
const COPIA_ABRIR: usize = 0x574C;

#[derive(Clone, Copy, PartialEq)]
enum Alvo {
    Adicionar,
    Livro(usize),
    Biblioteca,
    Sumario,
    Aparencia,
    Anterior,
    Proxima,
}

struct Leitura {
    id: String,
    pdf: bool,
    livro: epub::Livro,
    pagina: u32,
    paginas: u32,
    /// onde entrar no próximo capítulo carregado
    fim: bool,
    ancora: String,
    fracao: f32,
}

/// (o arquivo pedido, a obra importada ou o motivo da falha)
type Importado = (PathBuf, Result<Obra, epub::Erro>);

struct App {
    bib: Biblioteca,
    capas: Capas,
    /// capítulos de cada livro, para o progresso na biblioteca
    capitulos: std::collections::HashMap<String, usize>,
    lendo: Option<Leitura>,
    /// a roda somada por cima das margens, e até quando ela fica quieta depois de virar a página
    roda: f32,
    roda_depois: Option<std::time::Instant>,
    web_pronta: bool,
    web_pedida: bool,
    importando: u32,
    aviso: String,
    scroll: f32,
    altura: f32,
    hits: Vec<(Alvo, RectF)>,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}

fn local() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("WacOS").join("Books")
}
/// a pasta de um livro (id já conferido por `id_ok`)
fn pasta_de(id: &str) -> PathBuf {
    local().join("Livros").join(id)
}

fn salvar() {
    if modo_foto() {
        return;
    }
    write_lines(&data_path("livros.txt"), &a().bib.escrever(esc));
}

// ---------------------------------------------------------------- importar
fn indice_de(pasta: &Path) -> Option<epub::Livro> {
    let f = std::fs::File::open(pasta.join("livro.epub")).ok()?;
    epub::ler(&mut zip::ZipArchive::new(std::io::BufReader::new(f)).ok()?).ok()
}

/// copia e extrai para a biblioteca (numa thread)
fn importar_arquivo(origem: &Path) -> Result<Obra, epub::Erro> {
    let invalido = |_| epub::Erro::Invalido;
    let extensao = origem.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let nome = origem.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let id = epub::identidade(std::fs::File::open(origem).map_err(invalido)?).map_err(invalido)?;
    let pasta = pasta_de(&id);
    let mut obra = Obra { id, titulo: nome, aberto: agora_unix(), ..Default::default() };
    if extensao == "pdf" {
        obra.pdf = true;
        std::fs::create_dir_all(&pasta).map_err(invalido)?;
        std::fs::copy(origem, pasta.join("livro.pdf")).map_err(invalido)?;
        return Ok(obra);
    }
    let f = std::fs::File::open(origem).map_err(invalido)?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|_| epub::Erro::Invalido)?;
    let livro = epub::ler(&mut z)?;
    // extrai numa pasta ao lado e troca: uma extração pela metade nunca vira um livro
    let provisoria = pasta.with_extension("novo");
    let _ = std::fs::remove_dir_all(&provisoria);
    let feito = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&provisoria)?;
        epub::extrair(&mut z, &provisoria)?;
        // o zip fica junto: é dele que se lê o índice
        std::fs::copy(origem, provisoria.join("livro.epub"))?;
        let _ = std::fs::remove_dir_all(&pasta);
        std::fs::rename(&provisoria, &pasta)
    })();
    if feito.is_err() {
        let _ = std::fs::remove_dir_all(&provisoria);
        return Err(epub::Erro::Invalido);
    }
    if !livro.titulo.is_empty() {
        obra.titulo = livro.titulo;
    }
    obra.autor = livro.autor;
    obra.capa = livro.capa.unwrap_or_default();
    Ok(obra)
}

fn importar(caminhos: Vec<PathBuf>) {
    let h = wnd().0 as usize;
    a().importando += caminhos.len() as u32;
    a().aviso.clear();
    std::thread::spawn(move || {
        for c in caminhos {
            let r = importar_arquivo(&c);
            let p = Box::into_raw(Box::new((c, r)));
            unsafe {
                if PostMessageW(HWND(h as *mut _), WM_IMPORTADO, WPARAM(0), LPARAM(p as isize)).is_err() {
                    drop(Box::from_raw(p));
                }
            }
        }
    });
    invalidate();
}

fn escolher() {
    if let Some(p) = pick_file(false, &[(&tr("Livros (EPUB e PDF)"), "*.epub;*.pdf")], None, None) {
        importar(vec![PathBuf::from(p)]);
    }
}

// ---------------------------------------------------------------- ler
fn abrir(id: &str) {
    let Some(i) = a().bib.obras.iter().position(|o| o.id == id) else { return };
    let o = a().bib.obras[i].clone();
    let pasta = pasta_de(&o.id);
    let livro = if o.pdf {
        if !pasta.join("livro.pdf").is_file() {
            a().aviso = tr("Não foi possível abrir este livro");
            return;
        }
        epub::Livro { titulo: o.titulo.clone(), ..Default::default() }
    } else {
        match indice_de(&pasta) {
            Some(l) => l,
            None => {
                a().aviso = tr("Não foi possível abrir este livro");
                invalidate();
                return;
            }
        }
    };
    a().bib.obras[i].aberto = agora_unix();
    let capitulo = o.capitulo.min(livro.ordem.len().saturating_sub(1));
    a().bib.obras[i].capitulo = capitulo;
    salvar();
    a().lendo = Some(Leitura { id: o.id.clone(), pdf: o.pdf, livro, pagina: 0, paginas: 0, fim: false, ancora: String::new(), fracao: o.fracao });
    a().aviso.clear();
    leitor::pasta(&pasta);
    titulo_janela(&o.titulo);
    if a().web_pronta {
        carregar_capitulo();
    } else if !a().web_pedida {
        a().web_pedida = true;
        leitor::criar(wnd(), &local().join("WebView2"), avisar);
    }
    invalidate();
}

fn titulo_janela(t: &str) {
    let t = wz(t);
    unsafe {
        let _ = SetWindowTextW(wnd(), pc(&t));
    }
}

fn voltar_biblioteca() {
    a().lendo = None;
    leitor::mostrar(false);
    leitor::navegar("about:blank");
    a().aviso.clear();
    titulo_janela(&tr("Livros"));
    unsafe {
        let _ = SetFocus(wnd());
    }
    salvar();
    invalidate();
}

fn endereco_pdf(p: &Path) -> String {
    let c = p.to_string_lossy().replace('\\', "/");
    // a letra da unidade fica como está; o resto vai codificado
    match c.split_once(":/") {
        Some((unidade, resto)) => format!("file:///{unidade}:/{}", epub::codificar(resto)),
        None => format!("file:///{}", epub::codificar(&c)),
    }
}

fn carregar_capitulo() {
    let Some(l) = &a().lendo else { return };
    if !a().web_pronta {
        return;
    }
    if l.pdf {
        leitor::navegar(&endereco_pdf(&pasta_de(&l.id).join("livro.pdf")));
    } else {
        let Some(i) = a().bib.obras.iter().find(|o| o.id == l.id).map(|o| o.capitulo) else { return };
        let Some(c) = l.livro.ordem.get(i) else { return };
        leitor::navegar(&format!("{}{}", leitor::HOST, epub::codificar(c)));
    }
    ajustar_web();
    leitor::mostrar(true);
}

fn ajustar_web() {
    let Some(l) = &a().lendo else { return };
    let s_ = sc();
    let sz = size();
    let (lado, pe) = if l.pdf { (0.0, 0.0) } else { (MARGEM, PE) };
    leitor::lugar(RECT {
        left: (lado * s_).round() as i32,
        top: (BARRA * s_).round() as i32,
        right: ((sz.width - lado) * s_).round() as i32,
        bottom: ((sz.height - pe) * s_).round() as i32,
    });
}

/// (fundo, letra, link)
fn cores_pagina() -> (&'static str, &'static str, &'static str, (u8, u8, u8), u8) {
    let tema = match a().bib.tema {
        0 => {
            if dark() {
                3
            } else {
                1
            }
        }
        t => t,
    };
    match tema {
        2 => ("#f8f1e3", "#3b2f22", "#8a5a1e", (248, 241, 227), 2),
        3 => ("#1e1e1e", "#d8d8da", "#6cb0ff", (30, 30, 30), 3),
        _ => ("#ffffff", "#1d1d1f", "#0066cc", (255, 255, 255), 1),
    }
}

/// monta as páginas do capítulo carregado. `novo`: acabou de carregar (entra no lugar guardado)
fn paginar(novo: bool) {
    let Some(l) = a().lendo.as_mut().filter(|l| !l.pdf) else { return };
    let (fracao, fim, ancora) = if novo { (l.fracao, std::mem::take(&mut l.fim), std::mem::take(&mut l.ancora)) } else { (-1.0, false, String::new()) };
    let (fundo, tinta, link, k, tema) = cores_pagina();
    leitor::fundo(k);
    // a âncora vem do livro: só letras, números e os sinais comuns de um id entram no texto do script
    let ancora: String = ancora.chars().filter(|c| c.is_alphanumeric() || "-_.:".contains(*c)).collect();
    leitor::montar_paginas(&format!(
        "{{fundo:'{fundo}',tinta:'{tinta}',link:'{link}',letra:{},trocarCores:{},fracao:{fracao:.4},fim:{fim},ancora:'{ancora}'}}",
        a().bib.letra,
        tema == 3
    ));
}

/// vai para o capítulo `i` (no começo, no fim ou numa âncora)
fn capitulo(i: usize, fim: bool, ancora: &str) {
    let Some(l) = a().lendo.as_mut() else { return };
    if i >= l.livro.ordem.len() {
        return;
    }
    let id = l.id.clone();
    l.fracao = 0.0;
    l.fim = fim;
    l.ancora = ancora.to_string();
    l.pagina = 0;
    l.paginas = 0;
    if let Some(o) = a().bib.obras.iter_mut().find(|o| o.id == id) {
        o.capitulo = i;
        o.fracao = 0.0;
    }
    carregar_capitulo();
    invalidate();
}

fn capitulo_atual() -> usize {
    let Some(l) = &a().lendo else { return 0 };
    a().bib.obras.iter().find(|o| o.id == l.id).map(|o| o.capitulo).unwrap_or(0)
}

/// o que o WebView2 avisa (chega pela fila de mensagens para não reentrar no estado)
fn avisar(k: usize, dado: String) {
    let p = Box::into_raw(Box::new(dado));
    unsafe {
        if PostMessageW(app2d::wnd(), WM_AVISO, WPARAM(k), LPARAM(p as isize)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

fn aviso_da_web(k: usize, dado: String) {
    match k {
        leitor::AVISO_PRONTO => {
            a().web_pronta = true;
            carregar_capitulo();
        }
        leitor::AVISO_FALHOU => {
            a().web_pedida = false;
            if a().lendo.is_some() {
                voltar_biblioteca();
                a().aviso = tr("Este app precisa do WebView2 Runtime da Microsoft. Instale-o em go.microsoft.com/fwlink/p/?LinkId=2124703 e abra o app de novo.");
            }
        }
        leitor::AVISO_CARREGOU => paginar(true),
        leitor::AVISO_LINK => {
            // um link do texto para outro capítulo (o próprio app também navega: aí o capítulo já é o atual)
            let Some(resto) = dado.strip_prefix(leitor::HOST) else { return };
            let (caminho, ancora) = resto.split_once('#').unwrap_or((resto, ""));
            let caminho = epub::decodificar(caminho);
            let atual = capitulo_atual();
            let Some(l) = a().lendo.as_mut() else { return };
            let Some(i) = l.livro.ordem.iter().position(|c| *c == caminho) else { return };
            if i != atual {
                l.ancora = epub::decodificar(ancora);
                l.fracao = 0.0;
                l.fim = false;
                let id = l.id.clone();
                if let Some(o) = a().bib.obras.iter_mut().find(|o| o.id == id) {
                    o.capitulo = i;
                    o.fracao = 0.0;
                }
            } else if !ancora.is_empty() {
                l.ancora = epub::decodificar(ancora);
            }
        }
        leitor::AVISO_PAGINA => {
            let mut n = dado.split_whitespace().filter_map(|x| x.parse::<u32>().ok());
            let (Some(p), Some(t)) = (n.next(), n.next()) else { return };
            let Some(l) = a().lendo.as_mut() else { return };
            l.pagina = p;
            l.paginas = t.max(1);
            l.fracao = p as f32 / t.max(1) as f32;
            let (id, f) = (l.id.clone(), l.fracao);
            if let Some(o) = a().bib.obras.iter_mut().find(|o| o.id == id) {
                o.fracao = f;
            }
            unsafe {
                // grava quando as viradas param
                SetTimer(wnd(), 1, 800, None);
            }
        }
        leitor::AVISO_PROXIMO => {
            let i = capitulo_atual();
            capitulo(i + 1, false, "");
        }
        leitor::AVISO_ANTERIOR => {
            let i = capitulo_atual();
            if i > 0 {
                capitulo(i - 1, true, "");
            }
        }
        leitor::AVISO_SAIR => voltar_biblioteca(),
        _ => {}
    }
    invalidate();
}

// ---------------------------------------------------------------- menus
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

fn menu_sumario(r: RectF) {
    let Some(l) = &a().lendo else { return };
    let atual = l.livro.ordem.get(capitulo_atual()).cloned().unwrap_or_default();
    let mut itens: Vec<(usize, String, bool)> = Vec::new();
    let mut destinos = Vec::new();
    for (k, e) in l.livro.sumario.iter().take(300).enumerate() {
        let caminho = e.destino.split('#').next().unwrap_or("");
        let t: String = e.titulo.chars().take(70).collect();
        itens.push((k + 1, format!("{}{}", "    ".repeat(e.nivel as usize), t.replace('&', "&&")), caminho == atual && !e.destino.contains('#')));
        destinos.push(e.destino.clone());
    }
    if itens.is_empty() {
        for (k, c) in l.livro.ordem.iter().take(300).enumerate() {
            itens.push((k + 1, cf!(tr("Capítulo %d"), k as i32 + 1), *c == atual));
            destinos.push(c.clone());
        }
    }
    let k = menu(&itens, ponto_tela(r.left, r.bottom + 4.0));
    let Some(d) = k.checked_sub(1).and_then(|k| destinos.get(k)) else { return };
    let (caminho, ancora) = d.split_once('#').unwrap_or((d, ""));
    let Some(i) = a().lendo.as_ref().and_then(|l| l.livro.ordem.iter().position(|c| c == caminho)) else { return };
    capitulo(i, false, ancora);
}

fn mudar_letra(delta: i32) {
    a().bib.letra = (a().bib.letra as i32 + delta).clamp(LETRA_MIN as i32, LETRA_MAX as i32) as u32;
    salvar();
    paginar(false);
}

fn menu_aparencia(r: RectF) {
    let t = a().bib.tema;
    let itens = vec![
        (10, tr("Aumentar a Letra") + "\tCtrl++", false),
        (11, tr("Diminuir a Letra") + "\tCtrl+-", false),
        (0, String::new(), false),
        (1, tr("Automático"), t == 0),
        (2, tr("Branco"), t == 1),
        (3, tr("Sépia"), t == 2),
        (4, tr("Escuro"), t == 3),
    ];
    match menu(&itens, ponto_tela(r.left, r.bottom + 4.0)) {
        10 => mudar_letra(10),
        11 => mudar_letra(-10),
        n @ 1..=4 => {
            a().bib.tema = n as u8 - 1;
            salvar();
            // o tema claro volta às cores do livro: recarrega o capítulo
            carregar_capitulo();
        }
        _ => {}
    }
}

fn remover(id: &str) {
    let Some(o) = a().bib.obras.iter().find(|o| o.id == id).cloned() else { return };
    let texto = cf!(tr("Remover “%s” da biblioteca? O arquivo original não é apagado."), o.titulo.clone());
    if message_box(&texto, &tr("Livros"), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    a().bib.obras.retain(|x| x.id != o.id);
    salvar();
    if biblioteca::id_ok(&o.id) {
        let _ = std::fs::remove_dir_all(pasta_de(&o.id));
    }
}

fn menu_livro(i: usize, p: POINT) {
    let Some(o) = a().bib.obras.get(i).cloned() else { return };
    let itens = vec![(1, tr("Abrir"), false), (2, tr("Mostrar no Finder"), false), (0, String::new(), false), (3, tr("Remover da Biblioteca"), false)];
    match menu(&itens, p) {
        1 => abrir(&o.id),
        2 => {
            mostrar_no_finder(&pasta_de(&o.id).join(if o.pdf { "livro.pdf" } else { "livro.epub" }).to_string_lossy());
        }
        3 => remover(&o.id),
        _ => {}
    }
}

// ---------------------------------------------------------------- desenho
fn botao_barra(r: RectF, alvo: Alvo, escuro: bool) {
    glass_button(r, escuro, false);
    bar_button(r);
    a().hits.push((alvo, r));
}

fn capa_de(o: &Obra, r: RectF) {
    let chave = format!("{}/{}", o.id, o.capa);
    if !o.capa.is_empty() && epub::caminho_ok(&o.capa) && a().capas.pedir(&chave) {
        let b = std::fs::read(pasta_de(&o.id).join(&o.capa)).ok().filter(|b| b.len() < 16 << 20).unwrap_or_default();
        a().capas.guardar(&chave, b);
    }
    unsafe {
        if let Some(b) = a().capas.bitmap(&chave, rt()) {
            let t = b.GetSize();
            if t.width > 0.0 && t.height > 0.0 {
                // inteira, apoiada embaixo, como na estante do Livros
                let k = ((r.right - r.left) / t.width).min((r.bottom - r.top) / t.height);
                let (w_, h) = (t.width * k, t.height * k);
                let x = (r.left + r.right - w_) / 2.0;
                let d = rf(x, r.bottom - h, x + w_, r.bottom);
                fill(rf(d.left + 2.0, d.top + 3.0, d.right + 2.0, d.bottom + 3.0), rgb(0, 0, 0, 0.18), 4.0);
                rt().DrawBitmap(&b, Some(&d), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                return;
            }
        }
    }
    // sem capa: uma cor tirada do livro e o título na frente
    const CORES: [(i32, i32, i32); 6] = [(181, 72, 60), (52, 101, 164), (88, 129, 87), (146, 100, 60), (110, 84, 148), (64, 72, 90)];
    let n = o.id.bytes().fold(0usize, |s, b| s.wrapping_mul(31).wrapping_add(b as usize));
    let (cr, cg, cb) = CORES[n % CORES.len()];
    fill(rf(r.left + 2.0, r.top + 3.0, r.right + 2.0, r.bottom + 3.0), rgb(0, 0, 0, 0.18), 5.0);
    fill(r, rgb(cr, cg, cb, 1.0), 5.0);
    fill(rf(r.left + 8.0, r.top, r.left + 9.0, r.bottom), rgb(0, 0, 0, 0.18), 0.0);
    let f = fmt_full(15.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER, true, None);
    let titulo: String = o.titulo.chars().take(90).collect();
    text(&titulo, &f, rf(r.left + 16.0, r.top + 20.0, r.right - 10.0, r.bottom - 40.0), rgb(255, 255, 255, 1.0));
    if o.pdf {
        let f = fmt_wa(11.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
        text("PDF", &f, rf(r.left, r.bottom - 30.0, r.right, r.bottom - 10.0), rgb(255, 255, 255, 0.8));
    }
}

fn desenhar_biblioteca(escuro: bool, tinta: Cor, cinza: Cor, fio: Cor) {
    let sz = size();
    let (x0, x1) = (40.0, sz.width - 40.0);
    const VAO: f32 = 34.0;
    let colunas = (((x1 - x0 + VAO) / (150.0 + VAO)).floor() as usize).max(2);
    let lado = (x1 - x0 - VAO * (colunas - 1) as f32) / colunas as f32;
    let (ac, linha) = (lado * 1.45, lado * 1.45 + 66.0);
    let y0 = BARRA + 16.0 - a().scroll;
    push_clip(rf(0.0, BARRA, sz.width, sz.height));
    let ordem = a().bib.em_ordem();
    for (k, &i) in ordem.iter().enumerate() {
        let x = x0 + (k % colunas) as f32 * (lado + VAO);
        let y = y0 + (k / colunas) as f32 * linha;
        if y + linha < BARRA || y > sz.height {
            continue;
        }
        let o = a().bib.obras[i].clone();
        let r = rf(x, y, x + lado, y + ac);
        capa_de(&o, r);
        text(&o.titulo, &fmt_w(12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, r.bottom + 8.0, x + lado, r.bottom + 26.0), tinta);
        text(&o.autor, &fmt(11.5), rf(x, r.bottom + 26.0, x + lado, r.bottom + 42.0), cinza);
        let capitulos = *a().capitulos.entry(o.id.clone()).or_insert_with(|| if o.pdf { 0 } else { indice_de(&pasta_de(&o.id)).map(|l| l.ordem.len()).unwrap_or(0) });
        let p = Biblioteca::progresso(&o, capitulos);
        let estado = if o.pdf {
            "PDF".to_string()
        } else if p == 0 {
            tr("Novo")
        } else {
            format!("{p}%")
        };
        text(&estado, &fmt_w(10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(x, r.bottom + 42.0, x + lado, r.bottom + 56.0), cinza);
        if y + ac > BARRA {
            a().hits.push((Alvo::Livro(i), rf(x, y.max(BARRA), x + lado, y + ac)));
        }
    }
    a().altura = ordem.len().div_ceil(colunas) as f32 * linha + 32.0;
    let centro = fmt_wa(15.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    if ordem.is_empty() {
        let m = sz.height / 2.0;
        text(&tr("Sua biblioteca está vazia"), &fmt_wa(20.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER), rf(0.0, m - 60.0, sz.width, m - 28.0), tinta);
        text(&tr("Arraste arquivos EPUB ou PDF para cá, ou use o botão +"), &centro, rf(0.0, m - 24.0, sz.width, m + 4.0), cinza);
    }
    pop_clip();

    fill(rf(0.0, 0.0, sz.width, BARRA), if escuro { rgb(30, 30, 30, 1.0) } else { rgb(250, 250, 250, 1.0) }, 0.0);
    fill(rf(0.0, BARRA - 0.5, sz.width, BARRA), fio, 0.0);
    let inicio = if bar() > 0.0 { 92.0 } else { 16.0 };
    text(&tr("Biblioteca"), &fmt_w(14.0, DWRITE_FONT_WEIGHT_BOLD), rf(inicio, 0.0, inicio + 300.0, BARRA), tinta);
    let dir = if bar() > 0.0 && comum::semaforo::direita() { 84.0 } else { 0.0 };
    let r = rf(sz.width - dir - 46.0, 10.0, sz.width - dir - 14.0, 42.0);
    botao_barra(r, Alvo::Adicionar, escuro);
    icon_plus(pt((r.left + r.right) / 2.0, 26.0), tinta, 6.0);
    let rodape = if a().importando > 0 { tr("Adicionando…") } else { a().aviso.clone() };
    if !rodape.is_empty() {
        let r = rf(40.0, sz.height - 40.0, sz.width - 40.0, sz.height - 10.0);
        fill(r, if escuro { rgb(60, 60, 64, 0.96) } else { rgb(236, 236, 240, 0.96) }, 10.0);
        text(&rodape, &centro, r, tinta);
    }
}

fn desenhar_leitor(escuro: bool) {
    let Some(l) = &a().lendo else { return };
    let (pdf, titulo, pagina, paginas, n) = (l.pdf, l.livro.titulo.clone(), l.pagina, l.paginas, l.livro.ordem.len());
    let sz = size();
    let (_, _, _, k, tema) = cores_pagina();
    let fundo = if pdf {
        if escuro {
            rgb(30, 30, 30, 1.0)
        } else {
            rgb(250, 250, 250, 1.0)
        }
    } else {
        rgb(k.0 as i32, k.1 as i32, k.2 as i32, 1.0)
    };
    let e = if pdf { escuro } else { tema == 3 };
    let tinta = if e { rgb(216, 216, 218, 1.0) } else { rgb(50, 42, 34, 1.0) };
    let cinza = if e { rgb(140, 140, 146, 1.0) } else { rgb(134, 128, 120, 1.0) };
    clear(fundo);
    let esq = if bar() > 0.0 { comum::semaforo::faixa_esq() } else { 0.0 };
    let r = rf(esq + 10.0, 10.0, esq + 42.0, 42.0);
    botao_barra(r, Alvo::Biblioteca, e);
    polyline(&[pt(r.left + 19.0, 20.0), pt(r.left + 13.0, 26.0), pt(r.left + 19.0, 32.0)], tinta, 1.8, false);
    let dir = if bar() > 0.0 && comum::semaforo::direita() { 84.0 } else { 0.0 };
    if !pdf {
        let r = rf(esq + 50.0, 10.0, esq + 82.0, 42.0);
        botao_barra(r, Alvo::Sumario, e);
        for dy in [-5.0, 0.0, 5.0] {
            line(pt(r.left + 9.0, 26.0 + dy), pt(r.left + 11.0, 26.0 + dy), tinta, 1.8);
            line(pt(r.left + 14.0, 26.0 + dy), pt(r.left + 23.0, 26.0 + dy), tinta, 1.6);
        }
        let r = rf(sz.width - dir - 50.0, 10.0, sz.width - dir - 14.0, 42.0);
        botao_barra(r, Alvo::Aparencia, e);
        text("Aa", &fmt_wa(15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER), r, tinta);
    }
    let centro = fmt_wa(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    text(&titulo, &centro, rf(esq + 96.0, 0.0, sz.width - dir - 96.0, BARRA), tinta);
    if pdf {
        return;
    }
    let meio = (BARRA + sz.height - PE) / 2.0;
    for (alvo, x, s_) in [(Alvo::Anterior, MARGEM / 2.0, 1.0f32), (Alvo::Proxima, sz.width - MARGEM / 2.0, -1.0)] {
        polyline(&[pt(x + 4.0 * s_, meio - 10.0), pt(x - 4.0 * s_, meio), pt(x + 4.0 * s_, meio + 10.0)], cinza, 2.0, false);
        a().hits.push((alvo, rf(x - MARGEM / 2.0, BARRA, x + MARGEM / 2.0, sz.height - PE)));
    }
    if paginas > 0 {
        let i = capitulo_atual();
        let total = Biblioteca::progresso(&Obra { capitulo: i, fracao: pagina as f32 / paginas as f32, ..Default::default() }, n);
        let t = cf!(tr("Página %d de %d do capítulo · %d%% do livro"), pagina as i32 + 1, paginas as i32, total as i32);
        text(&t, &fmt_wa(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER), rf(0.0, sz.height - PE, sz.width, sz.height - 4.0), cinza);
    }
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    let escuro = dark();
    let tinta = if escuro { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if escuro { rgb(152, 152, 157, 1.0) } else { rgb(120, 120, 128, 1.0) };
    let fio = if escuro { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) };
    if a().lendo.is_some() {
        desenhar_leitor(escuro);
    } else {
        clear(if escuro { rgb(30, 30, 30, 1.0) } else { rgb(250, 250, 250, 1.0) });
        desenhar_biblioteca(escuro, tinta, cinza, fio);
    }
    end_paint();
}

fn clicar(alvo: Alvo, r: RectF) {
    match alvo {
        Alvo::Adicionar => escolher(),
        Alvo::Livro(i) => {
            if let Some(id) = a().bib.obras.get(i).map(|o| o.id.clone()) {
                abrir(&id);
            }
        }
        Alvo::Biblioteca => voltar_biblioteca(),
        Alvo::Sumario => menu_sumario(r),
        Alvo::Aparencia => menu_aparencia(r),
        Alvo::Anterior => leitor::anterior(),
        Alvo::Proxima => leitor::proxima(),
    }
}

fn arquivos_soltos(d: HDROP) -> Vec<PathBuf> {
    let mut v = Vec::new();
    unsafe {
        for i in 0..DragQueryFileW(d, u32::MAX, None) {
            let mut b = [0u16; 1024];
            let n = DragQueryFileW(d, i, Some(&mut b)) as usize;
            v.push(PathBuf::from(from_w(&b[..n])));
        }
        DragFinish(d);
    }
    v.retain(|p| e_livro(p));
    v
}

fn e_livro(p: &Path) -> bool {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).is_some_and(|e| e == "epub" || e == "pdf")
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
                on_size(l);
                ajustar_web();
                if a().lendo.is_some() {
                    leitor::mostrar(w_.0 as u32 != SIZE_MINIMIZED);
                }
                return LRESULT(0);
            }
            WM_MOVE | WM_MOVING => leitor::moveu(),
            WM_DPICHANGED => {
                on_dpi(w_, l);
                ajustar_web();
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                if a().lendo.is_some() && a().bib.tema == 0 {
                    paginar(false);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let mm = &mut *(l.0 as *mut MINMAXINFO);
                let s_ = sc();
                mm.ptMinTrackSize = POINT { x: (560.0 * s_) as i32, y: (460.0 * s_) as i32 };
                return LRESULT(0);
            }
            WM_IMPORTADO => {
                let (origem, r) = *Box::from_raw(l.0 as *mut Importado);
                a().importando = a().importando.saturating_sub(1);
                match r {
                    Ok(obra) => {
                        let id = obra.id.clone();
                        match a().bib.obras.iter_mut().find(|o| o.id == id) {
                            // já estava: mantém o lugar de leitura
                            Some(o) => o.aberto = obra.aberto,
                            None => a().bib.obras.push(obra),
                        }
                        a().capitulos.remove(&id);
                        a().scroll = 0.0;
                        salvar();
                        // um só arquivo pedido: abre
                        if a().importando == 0 && a().lendo.is_none() {
                            abrir(&id);
                        }
                    }
                    Err(e) => {
                        let nome = origem.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let motivo = match e {
                            epub::Erro::Protegido => tr("“%s” é protegido por DRM e não pode ser aberto"),
                            epub::Erro::Invalido => tr("Não foi possível adicionar “%s”"),
                        };
                        a().aviso = cf!(motivo, nome);
                        if a().lendo.is_some() {
                            message_box(&a().aviso, &tr("Livros"), MB_OK | MB_ICONWARNING);
                        }
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            WM_AVISO => {
                let dado = *Box::from_raw(l.0 as *mut String);
                aviso_da_web(w_.0, dado);
                return LRESULT(0);
            }
            WM_COPYDATA => {
                let cd = &*(l.0 as *const COPYDATASTRUCT);
                if cd.dwData == COPIA_ABRIR && !cd.lpData.is_null() && cd.cbData <= 65536 {
                    let t = std::slice::from_raw_parts(cd.lpData as *const u16, cd.cbData as usize / 2);
                    let p = PathBuf::from(from_w(t));
                    if e_livro(&p) {
                        if a().lendo.is_some() {
                            voltar_biblioteca();
                        }
                        importar(vec![p]);
                    }
                    return LRESULT(1);
                }
                return LRESULT(0);
            }
            WM_DROPFILES => {
                let v = arquivos_soltos(HDROP(w_.0 as *mut _));
                if !v.is_empty() {
                    importar(v);
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                let _ = KillTimer(h, 1);
                salvar();
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                if a().lendo.is_some() {
                    // como no leitor.js: o touchpad de precisão manda muitas mensagens pequenas por gesto
                    let agora = std::time::Instant::now();
                    if a().roda_depois.is_none_or(|t| agora >= t) {
                        a().roda += wheel_delta(w_);
                        if a().roda.abs() >= 60.0 {
                            if a().roda < 0.0 {
                                leitor::proxima();
                            } else {
                                leitor::anterior();
                            }
                            a().roda = 0.0;
                            a().roda_depois = Some(agora + std::time::Duration::from_millis(220));
                        }
                    }
                } else {
                    let max = (a().altura - (size().height - BARRA)).max(0.0);
                    a().scroll = (a().scroll - wheel_delta(w_) / 120.0 * 90.0).clamp(0.0, max);
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = ponto();
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied();
                if let Some((k, r)) = alvo {
                    clicar(k, r);
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let (x, y) = ponto();
                if let Some((Alvo::Livro(i), _)) = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied() {
                    menu_livro(i, to_screen(h, get_x_lparam(l), get_y_lparam(l)));
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                let lendo = a().lendo.is_some();
                if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if ctrl && k == 'O' as u16 {
                    escolher();
                } else if ctrl && (k == 0xBB || k == VK_ADD.0) {
                    mudar_letra(10);
                } else if ctrl && (k == 0xBD || k == VK_SUBTRACT.0) {
                    mudar_letra(-10);
                } else if ctrl && k == '0' as u16 {
                    a().bib.letra = 110;
                    salvar();
                    paginar(false);
                } else if lendo && (k == VK_RIGHT.0 || k == VK_NEXT.0 || k == VK_SPACE.0) {
                    leitor::proxima();
                } else if lendo && (k == VK_LEFT.0 || k == VK_PRIOR.0) {
                    leitor::anterior();
                } else if lendo && (k == VK_ESCAPE.0 || k == VK_BACK.0) {
                    voltar_biblioteca();
                }
                invalidate();
                return LRESULT(0);
            }
            WM_DESTROY => {
                salvar();
                leitor::fechar();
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
    let arquivo = std::env::args().nth(1).map(PathBuf::from).filter(|p| e_livro(p) && p.is_file()).map(|p| std::path::absolute(&p).unwrap_or(p));
    // um de cada: dois gravariam a mesma biblioteca. O segundo passa o arquivo para o primeiro
    if !modo_foto() {
        if let Some(h) = find_window(CLASSE) {
            unsafe {
                if let Some(p) = &arquivo {
                    let t = wz(&p.to_string_lossy());
                    let cd = COPYDATASTRUCT { dwData: COPIA_ABRIR, cbData: (t.len() * 2) as u32, lpData: t.as_ptr() as *mut _ };
                    SendMessageW(h, WM_COPYDATA, WPARAM(0), LPARAM(&cd as *const _ as isize));
                }
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            return;
        }
    }
    *A.get() = Some(App {
        bib: Biblioteca::ler(&read_lines(&data_path("livros.txt")), |l| split(l).iter().map(|c| unesc(c)).collect()),
        capas: Capas::default(),
        capitulos: Default::default(),
        lendo: None,
        roda: 0.0,
        roda_depois: None,
        web_pronta: false,
        web_pedida: false,
        importando: 0,
        aviso: String::new(),
        scroll: 0.0,
        altura: 0.0,
        hits: Vec::new(),
    });
    set_bar_wanted(BARRA);
    let Some(h) = create_main(CLASSE, &tr("Livros"), proc_, 1040, 720) else { std::process::exit(1) };
    unsafe {
        DragAcceptFiles(h, true);
    }
    show(h, SW_SHOWNORMAL);
    if let Some(p) = arquivo {
        importar(vec![p]);
    }
    foto_aguardar(|| a().importando > 0);
    std::process::exit(run());
}
