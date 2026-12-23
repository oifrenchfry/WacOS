//! Catálogo de Fontes (o Font Book do macOS): a grade das famílias instaladas, a ficha de cada uma com todas as
//! faces, um texto de amostra e a grade de caracteres; vistas em grade, amostra e lista; favoritas e coleções;
//! instalar (arrastar ou "+"), desativar, validar, exportar e remover as fontes do usuário.
//! Favoritas, coleções e desativadas em %APPDATA%\Shell\fontes-*.txt.
//!
//!   WacOSFontBook [fonte.ttf] [--foto saida.png]
#![windows_subsystem = "windows"]

mod catalogo;
mod extras;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use catalogo::{Face, Familia};
use comum::app2d::{self, *};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const BARRA: f32 = 52.0;
const LADO: f32 = 190.0;
const CARTAO: (f32, f32) = (150.0, 132.0);
const WM_FIELDLOST: u32 = WM_APP + 77;

const TODAS: usize = 0;
const USUARIO: usize = 1;
const FAVORITAS: usize = 2;
const MONO: usize = 3;
const DESATIVADAS: usize = 4;
/// as coleções da pessoa: COLECAO + índice
const COLECAO: usize = 10;

#[derive(Clone, Copy, PartialEq)]
enum Modo {
    Grade,
    Amostra,
    Lista,
}

#[derive(Clone, Copy)]
enum Alvo {
    Busca,
    Mais,
    Colecao(usize),
    Cartao(usize),
    Voltar,
    Estrela,
    Remover,
    Amostra,
    Face(usize),
    Menor,
    Maior,
    NovaColecao,
    Vista(Modo),
    /// índice em `desativadas`
    Desativada(usize),
    Caracteres,
    Caractere(char),
}

struct App {
    familias: Vec<Familia>,
    favoritas: HashSet<String>,
    colecao: usize,
    busca: String,
    /// índice em `familias`
    aberta: Option<usize>,
    face: usize,
    amostra: String,
    tamanho: f32,
    scroll: f32,
    altura: f32,
    hits: Vec<(Alvo, RectF)>,
    formatos: HashMap<String, IDWriteTextFormat>,
    modo: Modo,
    colecoes: Vec<extras::Colecao>,
    desativadas: Vec<catalogo::Desativada>,
    /// a grade de caracteres da face aberta (None: mostrando a amostra)
    caracteres: Option<Vec<char>>,
    copiado: Option<char>,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}

fn formato(fam: &str, face: &Face, tam: f32) -> Option<IDWriteTextFormat> {
    let chave = format!("{fam}|{}|{}|{}|{tam}", face.peso.0, face.inclinacao.0, face.largura.0);
    if let Some(f) = a().formatos.get(&chave) {
        return Some(f.clone());
    }
    let n = wz(fam);
    let f = unsafe { dw().CreateTextFormat(pc(&n), None, face.peso, face.inclinacao, face.largura, tam, comum::windows::core::w!("en-us")) }.ok()?;
    a().formatos.insert(chave, f.clone());
    Some(f)
}

/// a face "normal" da família: a mais perto do Regular
fn regular(f: &Familia) -> usize {
    f.faces
        .iter()
        .enumerate()
        .min_by_key(|(_, x)| (x.peso.0 - 400).abs() + if x.inclinacao == DWRITE_FONT_STYLE_NORMAL { 0 } else { 1000 } + (x.largura.0 - DWRITE_FONT_STRETCH_NORMAL.0).abs() * 100)
        .map(|(i, _)| i)
        .unwrap_or(0)
}

fn visiveis() -> Vec<usize> {
    let s = a();
    let q = s.busca.to_lowercase();
    s.familias
        .iter()
        .enumerate()
        .filter(|(_, f)| match s.colecao {
            USUARIO => f.usuario,
            FAVORITAS => s.favoritas.contains(&f.nome),
            MONO => f.mono,
            DESATIVADAS => false,
            n if n >= COLECAO => s.colecoes.get(n - COLECAO).is_some_and(|c| c.tem(f)),
            _ => true,
        })
        .filter(|(_, f)| q.is_empty() || f.nome.to_lowercase().contains(&q))
        .map(|(i, _)| i)
        .collect()
}

fn recarregar() {
    let aberta = a().aberta.map(|i| a().familias[i].nome.clone());
    a().formatos.clear();
    a().familias = catalogo::familias();
    a().desativadas = catalogo::desativadas();
    a().caracteres = None;
    a().aberta = aberta.and_then(|n| a().familias.iter().position(|f| f.nome == n));
    a().face = a().aberta.map(|i| regular(&a().familias[i])).unwrap_or(0);
    invalidate();
}

fn abrir(i: usize) {
    a().aberta = Some(i);
    a().face = regular(&a().familias[i]);
    a().scroll = 0.0;
    a().caracteres = None;
    a().copiado = None;
}

fn carregar_caracteres() {
    let Some(i) = a().aberta else { return };
    let f = &a().familias[i];
    let x = &f.faces[a().face.min(f.faces.len() - 1)];
    a().caracteres = Some(catalogo::caracteres(&f.nome, x.peso, x.largura, x.inclinacao));
}

fn avisar(t: &str) {
    message_box(t, &tr("Catálogo de Fontes"), MB_OK | MB_ICONINFORMATION);
}

fn menu(itens: &[(usize, String, bool)]) -> usize {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return 0 };
        for (id, texto, marcado) in itens {
            if *id == 0 {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            } else {
                append_menu(m, if *marcado { MF_CHECKED } else { MF_STRING }, *id, texto);
            }
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, wnd(), None).0;
        let _ = DestroyMenu(m);
        r as usize
    }
}

/// o nome digitado num campo no lugar do retângulo
fn pedir_nome(r: RectF, inicial: &str, feito: impl Fn(String) + 'static) {
    field_open(r, inicial, 13.0, false, move |t, key| {
        let t = t.replace('\t', " ").trim().to_string();
        if key != VK_ESCAPE.0 as i32 && !t.is_empty() && !t.starts_with('#') {
            feito(t);
            invalidate();
        }
    });
}

fn nova_colecao(r: RectF, com: Option<String>) {
    let base = tr("Nova Coleção");
    let mut nome = base.clone();
    let mut n = 2;
    while a().colecoes.iter().any(|c| c.nome == nome) {
        nome = format!("{base} {n}");
        n += 1;
    }
    a().colecoes.push(extras::Colecao { nome: nome.clone(), regra: None, familias: com.into_iter().collect() });
    extras::guardar(&a().colecoes);
    let i = a().colecoes.len() - 1;
    a().colecao = COLECAO + i;
    a().aberta = None;
    pedir_nome(r, &nome, move |novo| {
        if let Some(c) = a().colecoes.get_mut(i) {
            c.nome = novo;
            extras::guardar(&a().colecoes);
        }
    });
}

/// reúne as famílias cujo nome ou estilo tem o texto digitado
fn nova_inteligente(r: RectF) {
    pedir_nome(r, "", |regra| {
        a().colecoes.push(extras::Colecao { nome: cf!(tr("Contém “%ls”"), regra.clone()), regra: Some(regra), familias: Vec::new() });
        extras::guardar(&a().colecoes);
        a().colecao = COLECAO + a().colecoes.len() - 1;
        a().aberta = None;
        a().scroll = 0.0;
    });
}

fn exportar(v: &[Familia]) {
    let Some(pasta) = extras::escolher_pasta() else { return };
    let (ok, falhas) = extras::exportar(v, &pasta);
    if falhas > 0 {
        avisar(&cf!(tr("%d arquivos exportados; %d não puderam ser copiados."), ok as i32, falhas as i32));
    } else {
        avisar(&cf!(tr("%d arquivos exportados."), ok as i32));
    }
}

fn validar(v: &[Familia]) {
    let problemas = extras::validar(v, &a().familias);
    if problemas.is_empty() {
        avisar(&cf!(tr("Nenhum problema em %d famílias."), v.len() as i32));
    } else {
        let mostra: Vec<String> = problemas.iter().take(20).cloned().collect();
        avisar(&format!("{}\n\n{}", cf!(tr("%d problemas:"), problemas.len() as i32), mostra.join("\n")));
    }
}

fn desativar(i: usize) {
    let f = a().familias[i].clone();
    a().aberta = None;
    a().formatos.clear();
    let ok = catalogo::desativar(&f);
    recarregar();
    if !ok {
        avisar(&tr("Não foi possível desativar a fonte."));
    }
}

/// o botão direito numa família
fn menu_familia(i: usize, r: RectF) {
    let f = a().familias[i].clone();
    let mut itens = vec![(1, tr("Favorita"), a().favoritas.contains(&f.nome)), (0, String::new(), false)];
    for (k, c) in a().colecoes.iter().enumerate() {
        if c.regra.is_none() {
            itens.push((100 + k, c.nome.clone(), c.familias.contains(&f.nome)));
        }
    }
    itens.push((2, tr("Nova Coleção com Esta Fonte"), false));
    itens.push((0, String::new(), false));
    itens.push((3, tr("Validar"), false));
    itens.push((4, tr("Exportar…"), false));
    if f.usuario {
        itens.push((5, tr("Desativar"), false));
        itens.push((6, tr("Remover"), false));
    }
    match menu(&itens) {
        1 => {
            if !a().favoritas.remove(&f.nome) {
                a().favoritas.insert(f.nome.clone());
            }
            guardar_favoritas();
        }
        2 => nova_colecao(r, Some(f.nome.clone())),
        3 => validar(std::slice::from_ref(&f)),
        4 => exportar(std::slice::from_ref(&f)),
        5 => desativar(i),
        6 => {
            a().aberta = Some(i);
            remover_aberta();
        }
        n if n >= 100 => {
            if let Some(c) = a().colecoes.get_mut(n - 100) {
                if let Some(p) = c.familias.iter().position(|x| *x == f.nome) {
                    c.familias.remove(p);
                } else {
                    c.familias.push(f.nome.clone());
                }
                extras::guardar(&a().colecoes);
            }
        }
        _ => {}
    }
}

/// o botão direito numa coleção da barra lateral
fn menu_colecao(c: usize, r: RectF) {
    let do_usuario = c >= COLECAO;
    let mut itens = vec![(3, tr("Validar"), false), (4, tr("Exportar…"), false)];
    if do_usuario {
        itens.push((0, String::new(), false));
        itens.push((1, tr("Renomear"), false));
        itens.push((2, tr("Apagar Coleção"), false));
    }
    let antes = a().colecao;
    a().colecao = c;
    let v: Vec<Familia> = visiveis().iter().map(|&i| a().familias[i].clone()).collect();
    a().colecao = antes;
    match menu(&itens) {
        1 => {
            let k = c - COLECAO;
            if let Some(nome) = a().colecoes.get(k).map(|c| c.nome.clone()) {
                pedir_nome(r, &nome, move |novo| {
                    if let Some(c) = a().colecoes.get_mut(k) {
                        c.nome = novo;
                        extras::guardar(&a().colecoes);
                    }
                });
            }
        }
        2 => {
            if c - COLECAO < a().colecoes.len() {
                a().colecoes.remove(c - COLECAO);
                extras::guardar(&a().colecoes);
                a().colecao = TODAS;
                a().aberta = None;
            }
        }
        3 => validar(&v),
        4 => exportar(&v),
        _ => {}
    }
}

fn menu_desativada(k: usize) {
    let Some(nome) = a().desativadas.get(k).map(|d| d.familia.clone()) else { return };
    match menu(&[(1, tr("Ativar"), false), (2, tr("Remover"), false)]) {
        1 => {
            if !catalogo::ativar(&nome) {
                avisar(&tr("Não foi possível ativar a fonte."));
            }
            recarregar();
        }
        2 => {
            if message_box(&cf!(tr("Remover a fonte \"%ls\"? Os arquivos vão para a Lixeira."), nome.clone()), &tr("Catálogo de Fontes"), MB_OKCANCEL | MB_ICONWARNING) == IDOK {
                catalogo::remover_desativada(&nome);
                recarregar();
            }
        }
        _ => {}
    }
}

fn instalar(arquivos: &[PathBuf]) {
    let mut erros = Vec::new();
    let mut feitas = 0;
    for p in arquivos {
        match catalogo::instalar(p) {
            Ok(()) => feitas += 1,
            Err(e) => erros.push(format!("{}: {e}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())),
        }
    }
    if feitas > 0 {
        a().colecao = USUARIO;
        a().aberta = None;
        a().scroll = 0.0;
        recarregar();
    }
    if !erros.is_empty() {
        message_box(&erros.join("\n"), &tr("Catálogo de Fontes"), MB_OK | MB_ICONWARNING);
    }
}

fn escolher_e_instalar() {
    let tipo = format!("{} (.ttf, .otf, .ttc)", tr("Fontes"));
    if let Some(p) = pick_file(false, &[(&tipo, "*.ttf;*.otf;*.ttc;*.otc")], None, None) {
        instalar(&[PathBuf::from(p)]);
    }
}

fn remover_aberta() {
    let Some(i) = a().aberta else { return };
    let f = a().familias[i].clone();
    if !f.usuario {
        return;
    }
    let pergunta = cf!(tr("Remover a fonte \"%ls\"? Os arquivos vão para a Lixeira."), f.nome.clone());
    if message_box(&pergunta, &tr("Catálogo de Fontes"), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    a().aberta = None;
    a().formatos.clear();
    let ok = catalogo::remover(&f);
    recarregar();
    if !ok {
        message_box(&tr("Não foi possível remover a fonte."), &tr("Catálogo de Fontes"), MB_OK | MB_ICONWARNING);
    }
}

fn favoritar() {
    let Some(i) = a().aberta else { return };
    let n = a().familias[i].nome.clone();
    if !a().favoritas.remove(&n) {
        a().favoritas.insert(n);
    }
    guardar_favoritas();
}

fn guardar_favoritas() {
    let mut v: Vec<String> = a().favoritas.iter().cloned().collect();
    v.sort();
    write_lines(&data_path("fontes-favoritas.txt"), &v);
}

fn tinta() -> Cor {
    if dark() {
        rgb(245, 245, 247, 1.0)
    } else {
        rgb(29, 29, 31, 1.0)
    }
}
fn cinza() -> Cor {
    if dark() {
        rgb(152, 152, 157, 1.0)
    } else {
        rgb(120, 120, 128, 1.0)
    }
}

fn amostra_padrao() -> String {
    tr("ABCDEFGHIJKLM NOPQRSTUVWXYZ\nabcdefghijklm nopqrstuvwxyz\n0123456789 !?&@#$%")
}

/// vistas "amostra" (um bloco por família, com uma frase) e "lista" (o nome na própria fonte)
fn pintar_linhas(sz_w: f32, sz_h: f32, amostra: bool) {
    let v = visiveis();
    let alt = if amostra { 92.0 } else { 34.0 };
    a().altura = v.len() as f32 * alt + 24.0;
    let dark = dark();
    let frase = if a().amostra.is_empty() { tr("A ligeira raposa marrom pula sobre o cão preguiçoso.") } else { a().amostra.clone() };
    for (k, &i) in v.iter().enumerate() {
        let y = BARRA + 12.0 + k as f32 * alt - a().scroll;
        if y + alt < BARRA || y > sz_h {
            continue;
        }
        let f = &a().familias[i];
        let nome = f.nome.clone();
        let estilos = f.faces.len();
        let face = f.faces[regular(f)].clone();
        let r = rf(LADO + 12.0, y, sz_w - 12.0, y + alt - 4.0);
        if amostra {
            text(&nome, &fmt_w(11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(r.left + 10.0, y + 2.0, r.right, y + 20.0), cinza());
            if let Some(tf) = formato(&nome, &face, 34.0) {
                unsafe {
                    let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                    let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let _ = tf.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                }
                text(&frase, &tf, rf(r.left + 10.0, y + 20.0, r.right - 8.0, y + alt - 8.0), tinta());
            }
        } else {
            if let Some(tf) = formato(&nome, &face, 16.0) {
                unsafe {
                    let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                    let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                }
                text(&nome, &tf, rf(r.left + 10.0, y, r.right - 90.0, y + alt - 4.0), tinta());
            }
            text(&cf!(tr("%d estilos"), estilos as i32), &fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING), rf(r.right - 90.0, y + 6.0, r.right - 10.0, y + 26.0), cinza());
        }
        fill(rf(r.left, y + alt - 2.5, r.right, y + alt - 2.0), if dark { rgb(255, 255, 255, 0.08) } else { rgb(0, 0, 0, 0.08) }, 0.0);
        a().hits.push((Alvo::Cartao(i), r));
    }
    if v.is_empty() {
        let c = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
        text(&tr("Nenhuma fonte"), &c, rf(LADO, BARRA, sz_w, sz_h - BARRA), cinza());
    }
}

/// as fontes desativadas não carregam: só o nome, apagado
fn pintar_desativadas(sz_w: f32, sz_h: f32) {
    let n = a().desativadas.len();
    a().altura = n as f32 * 34.0 + 24.0;
    for k in 0..n {
        let y = BARRA + 12.0 + k as f32 * 34.0 - a().scroll;
        let r = rf(LADO + 12.0, y, sz_w - 12.0, y + 30.0);
        text(&a().desativadas[k].familia.clone(), &fmt(14.0), rf(r.left + 10.0, y, r.right - 120.0, y + 30.0), cinza());
        text(&tr("Desativada"), &fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING), rf(r.right - 120.0, y + 6.0, r.right - 10.0, y + 26.0), cinza());
        a().hits.push((Alvo::Desativada(k), r));
    }
    if n == 0 {
        let c = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
        text(&tr("Nenhuma fonte"), &c, rf(LADO, BARRA, sz_w, sz_h - BARRA), cinza());
    }
}

fn pintar_grade(sz_w: f32, sz_h: f32) {
    let v = visiveis();
    let x0 = LADO + 16.0;
    let larg = sz_w - x0 - 16.0;
    let cols = ((larg / CARTAO.0).floor() as usize).max(1);
    let cw = larg / cols as f32;
    let linhas = v.len().div_ceil(cols);
    a().altura = linhas as f32 * CARTAO.1 + 24.0;
    let nome_f = fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let card = if dark() { rgb(44, 44, 46, 1.0) } else { rgb(245, 245, 247, 1.0) };
    for (k, &i) in v.iter().enumerate() {
        let x = x0 + (k % cols) as f32 * cw;
        let y = BARRA + 12.0 + (k / cols) as f32 * CARTAO.1 - a().scroll;
        if y + CARTAO.1 < BARRA || y > sz_h {
            continue;
        }
        let r = rf(x + 6.0, y, x + cw - 6.0, y + CARTAO.1 - 34.0);
        fill(r, card, 10.0);
        let f = &a().familias[i];
        let nome = f.nome.clone();
        let face = f.faces[regular(f)].clone();
        if let Some(tf) = formato(&nome, &face, 44.0) {
            unsafe {
                let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            text("Ag", &tf, r, tinta());
        }
        text(&nome, &nome_f, rf(x + 4.0, r.bottom + 4.0, x + cw - 4.0, r.bottom + 24.0), tinta());
        a().hits.push((Alvo::Cartao(i), rf(r.left, r.top, r.right, r.bottom + 24.0)));
    }
    if v.is_empty() {
        let c = fmt_wa(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
        text(&tr("Nenhuma fonte"), &c, rf(LADO, BARRA, sz_w, sz_h - BARRA), cinza());
    }
}

fn pintar_ficha(i: usize, sz_w: f32, sz_h: f32) {
    let f = a().familias[i].clone();
    let face = f.faces[a().face.min(f.faces.len() - 1)].clone();
    let x = LADO + 24.0;
    let w_ = sz_w - 24.0;
    let dark = dark();
    let mut y = BARRA + 12.0 - a().scroll;
    text(&f.nome, &fmt_wa(19.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER), rf(x, y, w_, y + 30.0), cinza());
    y += 38.0;
    // faces: uma "pílula" por estilo, quebrando a linha
    let pf = fmt_wa(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    let mut px = x;
    for (k, fc) in f.faces.iter().enumerate() {
        let larg = text_w(&pf, &fc.estilo) + 22.0;
        if px + larg > w_ && px > x {
            px = x;
            y += 30.0;
        }
        let r = rf(px, y, px + larg, y + 26.0);
        let on = k == a().face;
        fill(r, if on { kit::destaque() } else if dark { rgb(255, 255, 255, 0.08) } else { rgb(0, 0, 0, 0.05) }, 13.0);
        text(&fc.estilo, &pf, r, if on { rgb(255, 255, 255, 1.0) } else { tinta() });
        a().hits.push((Alvo::Face(k), r));
        px += larg + 6.0;
    }
    y += 36.0;
    let rot = if a().caracteres.is_some() { tr("Amostra") } else { tr("Caracteres") };
    let larg = text_w(&pf, &rot) + 26.0;
    let r = rf(x, y, x + larg, y + 26.0);
    fill(r, if dark { rgb(255, 255, 255, 0.08) } else { rgb(0, 0, 0, 0.05) }, 6.0);
    text(&rot, &pf, r, tinta());
    a().hits.push((Alvo::Caracteres, r));
    if let Some(c) = a().copiado {
        text(&cf!(tr("Copiado: %ls"), c.to_string()), &fmt(11.5), rf(r.right + 12.0, y + 5.0, w_, y + 26.0), cinza());
    }
    y += 36.0;
    if let Some(v) = a().caracteres.clone() {
        let lado = 46.0;
        let cols = (((w_ - x) / lado).floor() as usize).max(1);
        let tf = formato(&f.nome, &face, 22.0);
        if let Some(tf) = &tf {
            unsafe {
                let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
        }
        for (k, c) in v.iter().enumerate() {
            let cy = y + (k / cols) as f32 * lado;
            if cy + lado < BARRA || cy > sz_h {
                continue;
            }
            let r = rf(x + (k % cols) as f32 * lado, cy, x + (k % cols) as f32 * lado + lado - 4.0, cy + lado - 4.0);
            fill(r, if dark { rgb(255, 255, 255, 0.06) } else { rgb(0, 0, 0, 0.04) }, 6.0);
            if let Some(tf) = &tf {
                text(&c.to_string(), tf, r, tinta());
            }
            a().hits.push((Alvo::Caractere(*c), r));
        }
        y += v.len().div_ceil(cols) as f32 * lado;
        a().altura = y + a().scroll - BARRA + 16.0;
        return;
    }
    // amostra (clique para trocar o texto)
    let amostra = if a().amostra.is_empty() { amostra_padrao() } else { a().amostra.clone() };
    let tam = a().tamanho;
    let caixa_topo = y;
    if let Some(tf) = formato(&f.nome, &face, tam) {
        unsafe {
            let _ = tf.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            let _ = tf.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            let t = w(&amostra);
            if let Ok(l) = dw().CreateTextLayout(&t, &tf, (w_ - x).max(40.0), 100_000.0) {
                let mut m = DWRITE_TEXT_METRICS::default();
                if l.GetMetrics(&mut m).is_ok() {
                    br().SetColor(&tinta());
                    rt().DrawTextLayout(pt(x, y), &l, br(), comum::windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                    y += m.height;
                }
            }
        }
    }
    a().hits.push((Alvo::Amostra, rf(x, caixa_topo, w_, y.max(caixa_topo + 30.0))));
    y += 24.0;
    fill(rf(x, y, w_, y + 0.5), if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) }, 0.0);
    y += 12.0;
    let rotulo = fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    let valor = fmt(11.5);
    let tipo = if f.usuario { tr("Só para este usuário") } else { tr("Todos os usuários") };
    let infos = [
        (tr("Nome completo"), face.completo.clone()),
        (tr("Nome PostScript"), face.postscript.clone()),
        (tr("Versão"), face.versao.clone()),
        (tr("Criador"), face.desenho.clone()),
        (tr("Direitos autorais"), face.direitos.clone()),
        (tr("Instalada"), tipo),
        (tr("Arquivo"), face.arquivo.clone()),
    ];
    for (k, v) in infos {
        if v.is_empty() {
            continue;
        }
        text(&k, &rotulo, rf(x, y, x + 110.0, y + 20.0), cinza());
        text(&v.replace(['\r', '\n'], " "), &valor, rf(x + 122.0, y, w_, y + 20.0), tinta());
        y += 22.0;
    }
    a().altura = y + a().scroll - BARRA + 16.0;
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    let dark = dark();
    let sz = size();
    clear(if dark { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) });
    let fio = if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) };

    push_clip(rf(LADO, BARRA, sz.width, sz.height));
    match a().aberta {
        Some(i) => pintar_ficha(i, sz.width, sz.height),
        None if a().colecao == DESATIVADAS => pintar_desativadas(sz.width, sz.height),
        None => match a().modo {
            Modo::Grade => pintar_grade(sz.width, sz.height),
            Modo::Amostra => pintar_linhas(sz.width, sz.height, true),
            Modo::Lista => pintar_linhas(sz.width, sz.height, false),
        },
    }
    pop_clip();

    // o que está debaixo da barra de cima não recebe clique
    a().hits.retain(|(_, r)| r.bottom > BARRA);
    for (_, r) in &mut a().hits {
        r.top = r.top.max(BARRA);
    }

    fill(rf(0.0, 0.0, LADO, sz.height), sidebar_color(), 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, sz.height), fio, 0.0);
    let linha = fmt(13.0);
    let icones_l = fmt_full(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(&icon_family()));
    let mut y = BARRA;
    let mut titulo = tr("Todas as Fontes");
    // três grupos, como no Catálogo de Fontes do Mac: as fixas, as inteligentes e as coleções
    let mut fixas = vec![(TODAS, tr("Todas as Fontes"), "\u{E8D2}"), (USUARIO, tr("Minhas Fontes"), "\u{E77B}"), (FAVORITAS, tr("Favoritas"), "\u{E734}")];
    if !a().desativadas.is_empty() {
        fixas.push((DESATIVADAS, tr("Desativadas"), "\u{E8F8}"));
    }
    let mut inteligentes = vec![(MONO, tr("Largura Fixa"), "\u{E713}")];
    let mut normais = Vec::new();
    for (k, c) in a().colecoes.iter().enumerate() {
        if c.regra.is_some() {
            inteligentes.push((COLECAO + k, c.nome.clone(), "\u{E713}"));
        } else {
            normais.push((COLECAO + k, c.nome.clone(), "\u{E8B7}"));
        }
    }
    for (cabecalho, grupo) in [(None, fixas), (Some(tr("Coleções Inteligentes")), inteligentes), (Some(tr("Coleções")), normais)] {
        if grupo.is_empty() {
            continue;
        }
        if let Some(t) = cabecalho {
            text(&t, &fmt_w(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD), rf(18.0, y + 8.0, LADO - 8.0, y + 26.0), cinza());
            y += 28.0;
        }
        for (i, nome, ic) in grupo {
            let r = rf(8.0, y, LADO - 8.0, y + 28.0);
            if i == a().colecao {
                // a escolhida: fundo cinza, como na barra lateral do Mac
                fill(r, if dark { rgb(255, 255, 255, 0.13) } else { rgb(0, 0, 0, 0.09) }, 6.0);
                titulo = nome.clone();
            }
            text(ic, &icones_l, rf(r.left + 6.0, r.top, r.left + 24.0, r.bottom), kit::destaque());
            text(&nome, &linha, rf(r.left + 30.0, r.top, r.right - 6.0, r.bottom), tinta());
            a().hits.push((Alvo::Colecao(i), r));
            y += 29.0;
        }
    }
    let r = rf(8.0, y + 6.0, LADO - 8.0, y + 32.0);
    text(&format!("+  {}", tr("Nova Coleção")), &fmt(12.0), rf(r.left + 10.0, r.top, r.right, r.bottom), cinza());
    a().hits.push((Alvo::NovaColecao, r));

    let icones = fmt_full(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(&icon_family()));
    let botao = |x: f32, ic: &str, alvo: Alvo, cor: Cor| {
        let r = rf(x, 10.0, x + 32.0, 42.0);
        glass_button(r, dark, false);
        text(ic, &icones, r, cor);
        a().hits.push((alvo, r));
        bar_button(r);
    };
    let x0 = LADO + 12.0;
    if let Some(i) = a().aberta {
        let f = a().familias[i].clone();
        botao(x0, "\u{E76B}", Alvo::Voltar, tinta());
        let fav = a().favoritas.contains(&f.nome);
        botao(x0 + 40.0, if fav { "\u{E735}" } else { "\u{E734}" }, Alvo::Estrela, if fav { rgb(255, 180, 0, 1.0) } else { tinta() });
        botao(x0 + 80.0, "\u{E738}", Alvo::Menor, tinta());
        botao(x0 + 116.0, "\u{E710}", Alvo::Maior, tinta());
        if f.usuario {
            botao(x0 + 164.0, "\u{E74D}", Alvo::Remover, tinta());
        }
    } else {
        let tf = fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD);
        let cont = cf!(tr("%d famílias"), visiveis().len() as i32);
        let lt = text_w(&tf, &titulo).max(text_w(&fmt(11.0), &cont)).min(160.0) + 4.0;
        text(&titulo, &tf, rf(x0 + 2.0, 8.0, x0 + 2.0 + lt, 27.0), tinta());
        text(&cont, &fmt(11.0), rf(x0 + 2.0, 26.0, x0 + 2.0 + lt, 43.0), cinza());
        botao(x0 + lt + 10.0, "\u{E710}", Alvo::Mais, tinta());
    }
    let larg = (sz.width - LADO - 360.0).clamp(120.0, 220.0);
    if a().aberta.is_none() {
        for (k, (ic, m)) in [("\u{F0E2}", Modo::Grade), ("\u{E8D2}", Modo::Amostra), ("\u{E8FD}", Modo::Lista)].into_iter().enumerate() {
            let x = sz.width - CAMPO_BARRA_DIR - larg - 118.0 + k as f32 * 36.0;
            if a().modo == m {
                fill(rf(x, 12.0, x + 32.0, 40.0), if dark { rgb(255, 255, 255, 0.13) } else { rgb(0, 0, 0, 0.08) }, 6.0);
            }
            botao(x, ic, Alvo::Vista(m), tinta());
        }
    }
    let cr = rf(sz.width - CAMPO_BARRA_DIR - larg, 10.0, sz.width - CAMPO_BARRA_DIR, 42.0);
    glass_field(cr, dark);
    icon_search(pt(cr.left + 17.0, 26.0), cinza(), 0.9);
    if app2d::s().field.h.0.is_null() {
        let q = a().busca.clone();
        text(&if q.is_empty() { tr("Buscar") } else { q.clone() }, &linha, rf(cr.left + 30.0, cr.top, cr.right - 8.0, cr.bottom), if q.is_empty() { cinza() } else { tinta() });
    }
    a().hits.push((Alvo::Busca, cr));
    bar_button(cr);
    end_paint();
}

fn campo(alvo: Alvo, r: RectF) {
    match alvo {
        Alvo::Busca => {
            let q = a().busca.clone();
            field_open(rf(r.left + 30.0, r.top, r.right - 12.0, r.bottom), &q, 13.0, false, |t, key| {
                a().busca = if key == VK_ESCAPE.0 as i32 { String::new() } else { t };
                a().aberta = None;
                a().scroll = 0.0;
            });
        }
        _ => {
            let atual = if a().amostra.is_empty() { String::new() } else { a().amostra.clone() };
            field_open(rf(r.left, r.top, r.right, r.top + 30.0), &atual, 15.0, false, |t, key| {
                if key != VK_ESCAPE.0 as i32 {
                    a().amostra = t;
                }
            });
        }
    }
}

fn rolar(d: f32) {
    let mx = (a().altura - (size().height - BARRA)).max(0.0);
    a().scroll = (a().scroll + d).clamp(0.0, mx);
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
                mm.ptMinTrackSize = POINT { x: (700.0 * s_) as i32, y: (380.0 * s_) as i32 };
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
            WM_DROPFILES => {
                let d = HDROP(w_.0 as *mut _);
                let mut v = Vec::new();
                for i in 0..DragQueryFileW(d, u32::MAX, None) {
                    let mut b = [0u16; 1024];
                    let n = DragQueryFileW(d, i, Some(&mut b)) as usize;
                    v.push(PathBuf::from(from_w(&b[..n])));
                }
                DragFinish(d);
                instalar(&v);
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                field_close();
                rolar(-wheel_delta(w_) / 120.0 * 80.0);
                invalidate();
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                let alvo = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied();
                if !app2d::s().field.h.0.is_null() {
                    field_close();
                }
                let Some((alvo, r)) = alvo else {
                    invalidate();
                    return LRESULT(0);
                };
                match alvo {
                    Alvo::Busca | Alvo::Amostra => campo(alvo, r),
                    Alvo::Mais => escolher_e_instalar(),
                    Alvo::Colecao(c) => {
                        a().colecao = c;
                        a().aberta = None;
                        a().scroll = 0.0;
                    }
                    Alvo::Cartao(i) => abrir(i),
                    Alvo::Voltar => {
                        a().aberta = None;
                        a().scroll = 0.0;
                    }
                    Alvo::Estrela => favoritar(),
                    Alvo::Remover => remover_aberta(),
                    Alvo::Face(k) => {
                        a().face = k;
                        if a().caracteres.is_some() {
                            carregar_caracteres();
                        }
                    }
                    Alvo::NovaColecao => match menu(&[(1, tr("Nova Coleção"), false), (2, tr("Nova Coleção Inteligente…"), false)]) {
                        1 => nova_colecao(r, None),
                        2 => nova_inteligente(r),
                        _ => {}
                    },
                    Alvo::Vista(m) => {
                        a().modo = m;
                        a().scroll = 0.0;
                    }
                    Alvo::Desativada(k) => menu_desativada(k),
                    Alvo::Caracteres => {
                        a().scroll = 0.0;
                        a().copiado = None;
                        if a().caracteres.take().is_none() {
                            carregar_caracteres();
                        }
                    }
                    Alvo::Caractere(c) => {
                        if comum::util::clipboard_set_text(h, &c.to_string()) {
                            a().copiado = Some(c);
                        }
                    }
                    Alvo::Menor => a().tamanho = (a().tamanho - 4.0).max(10.0),
                    Alvo::Maior => a().tamanho = (a().tamanho + 4.0).min(96.0),
                }
                invalidate();
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                match a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied() {
                    Some((Alvo::Cartao(i), r)) => menu_familia(i, rf(r.left, r.top, r.left + 200.0, r.top + 26.0)),
                    Some((Alvo::Colecao(c), r)) => menu_colecao(c, r),
                    Some((Alvo::Desativada(k), _)) => menu_desativada(k),
                    _ => {}
                }
                invalidate();
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if ctrl && k == 'O' as u16 {
                    escolher_e_instalar();
                } else if ctrl && k == 'F' as u16 {
                    if let Some((alvo, r)) = a().hits.iter().find(|(k, _)| matches!(k, Alvo::Busca)).copied() {
                        campo(alvo, r);
                    }
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if k == VK_ESCAPE.0 || k == VK_BACK.0 {
                    a().aberta = None;
                    a().scroll = 0.0;
                } else if k == VK_DOWN.0 {
                    rolar(60.0);
                } else if k == VK_UP.0 {
                    rolar(-60.0);
                } else if k == VK_F5.0 {
                    recarregar();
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
    catalogo::apagar_pendentes();
    *A.get() = Some(App {
        familias: catalogo::familias(),
        favoritas: read_lines(&data_path("fontes-favoritas.txt")).into_iter().filter(|l| !l.is_empty()).collect(),
        colecao: TODAS,
        busca: String::new(),
        aberta: None,
        face: 0,
        amostra: String::new(),
        tamanho: 36.0,
        scroll: 0.0,
        altura: 0.0,
        hits: Vec::new(),
        formatos: HashMap::new(),
        modo: Modo::Grade,
        colecoes: extras::ler(),
        desativadas: catalogo::desativadas(),
        caracteres: None,
        copiado: None,
    });
    set_bar_wanted(BARRA);
    set_bar_sempre(); // o Catálogo de Fontes do Mac tem a barra unificada também no Sequoia
    let Some(h) = create_main("WacOSFontBookJanela", &tr("Catálogo de Fontes"), proc_, 920, 620) else { std::process::exit(1) };
    unsafe {
        DragAcceptFiles(h, true);
    }
    show(h, SW_SHOWNORMAL);
    // aberto com um arquivo de fonte: pergunta se instala
    if let Some(p) = std::env::args().nth(1).filter(|x| !x.starts_with("--")) {
        let p = PathBuf::from(p);
        let nome = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if message_box(&cf!(tr("Instalar a fonte \"%ls\"?"), nome), &tr("Catálogo de Fontes"), MB_OKCANCEL | MB_ICONQUESTION) == IDOK {
            instalar(&[p]);
        }
    }
    std::process::exit(run());
}
