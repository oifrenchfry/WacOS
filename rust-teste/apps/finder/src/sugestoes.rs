//! A caixinha "Sugeridos" embaixo do nome que está sendo editado. O arquivo é lido fora da janela (só o começo dele) e
//! nada sai do computador; as regras estão em sugestao.rs.

use std::io::Read;
use std::sync::Mutex;

use comum::windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use comum::windows::Win32::Graphics::Direct2D::{ID2D1Brush, ID2D1RenderTarget, ID2D1SolidColorBrush};
use comum::windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use comum::windows::core::Interface;
use comum::*;

use crate::base::*;
use crate::desenho::{fill_rr, stroke_rr, text};
use crate::estado::*;
use crate::pasta::rename_rect;
use crate::Palette;
use crate::sugestao::{self, Pedido};

pub const WM_APP_NOMES: u32 = WM_APP + 16; // lParam: Box<(caminho, nomes)>

const LINHA: f32 = 22.0;
const TOPO: f32 = 20.0;

struct Caixa {
    /// o arquivo para quem são as sugestões
    caminho: String,
    nomes: Vec<String>,
    /// o que volta depois do nome escolhido (a extensão, quando o campo mostra)
    extensao: String,
    original: String,
    marcado: Option<usize>,
}
static CAIXA: Mutex<Option<Caixa>> = Mutex::new(None);

fn caixa() -> std::sync::MutexGuard<'static, Option<Caixa>> {
    CAIXA.lock().unwrap_or_else(|e| e.into_inner())
}

/// o nome e a extensão (com o ponto); pasta e arquivo que começa com ponto não têm
fn partes(nome: &str, dir: bool) -> (&str, &str) {
    match nome.rfind('.') {
        Some(i) if i > 0 && !dir => nome.split_at(i),
        _ => (nome, ""),
    }
}

/// os primeiros `max` bytes
fn comeco(caminho: &str, max: u64) -> Option<Vec<u8>> {
    let mut b = Vec::new();
    std::fs::File::open(caminho).ok()?.take(max).read_to_end(&mut b).ok()?;
    Some(b)
}

fn parte_do_zip(caminho: &str, nome: &str) -> Option<String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(caminho).ok()?).ok()?;
    let f = z.by_name(nome).ok()?;
    let mut b = Vec::new();
    f.take(256 * 1024).read_to_end(&mut b).ok()?;
    Some(String::from_utf8_lossy(&b).into_owned())
}

/// o título que está dentro do arquivo
fn titulo_de(caminho: &str, ext: &str) -> Option<String> {
    match ext {
        ".txt" | ".md" | ".markdown" | ".rtf" => {
            let b = comeco(caminho, 16 * 1024)?;
            let t = if b.starts_with(&[0xFF, 0xFE]) {
                let u: Vec<u16> = b[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                String::from_utf16_lossy(&u)
            } else {
                match std::str::from_utf8(&b) {
                    Ok(s) => s.to_string(),
                    Err(e) if e.valid_up_to() + 4 >= b.len() => String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned(),
                    Err(_) => b.iter().map(|&c| c as char).collect(),
                }
            };
            sugestao::primeira_linha(&t, ext)
        }
        ".docx" | ".xlsx" | ".pptx" => {
            let titulo = parte_do_zip(caminho, "docProps/core.xml").and_then(|x| sugestao::xml_marca(&x, "dc:title")).and_then(|t| sugestao::limpar(&t));
            titulo.or_else(|| if ext == ".docx" { sugestao::primeiro_paragrafo_docx(&parte_do_zip(caminho, "word/document.xml")?) } else { None })
        }
        ".odt" | ".ods" | ".odp" => parte_do_zip(caminho, "meta.xml").and_then(|x| sugestao::xml_marca(&x, "dc:title")).and_then(|t| sugestao::limpar(&t)),
        ".pdf" => sugestao::titulo_pdf(&comeco(caminho, 4 * 1024 * 1024)?),
        _ => None,
    }
}

/// começou a renomear o item `i`: procura as sugestões sem travar a janela
pub fn pedir(i: usize) {
    *caixa() = None;
    let Some(e) = s().items.get(i) else { return };
    if !s().sugerir_nomes || e.dir || crate::modo_foto() {
        return;
    }
    let (atual, ext) = partes(&e.name, false);
    let (atual, ext) = (atual.to_string(), ext.to_string());
    let extensao = if !ext.is_empty() && e.label.ends_with(&ext) { ext.clone() } else { String::new() };
    if ext.eq_ignore_ascii_case(".lnk") || ext.eq_ignore_ascii_case(".url") {
        return;
    }
    let pasta = parent(&e.path);
    let vizinhos: Vec<String> = s()
        .items
        .iter()
        .filter(|o| !o.dir && o.path != e.path && same_path(&parent(&o.path), &pasta))
        .map(|o| partes(&o.name, false).0.to_string())
        .take(2000)
        .collect();
    let st = local_st(e.mtime);
    let data = (st.wYear as i32, st.wMonth as u32, st.wDay as u32, st.wHour as u32, st.wMinute as u32);
    let midia = match ext.to_lowercase().as_str() {
        ".jpg" | ".jpeg" | ".png" | ".heic" | ".webp" => Some(tr("Foto")),
        ".mp4" | ".mov" | ".mkv" | ".webm" => Some(tr("Vídeo")),
        _ => None,
    };
    *caixa() = Some(Caixa { caminho: e.path.clone(), nomes: Vec::new(), extensao, original: e.label.clone(), marcado: None });
    let (caminho, na_nuvem) = (e.path.clone(), e.placeholder_nuvem);
    let hwnd = s().hwnd.0 as isize;
    std::thread::spawn(move || {
        // arquivo só na nuvem: ler o baixaria
        let titulo = if na_nuvem { None } else { titulo_de(&caminho, &ext.to_lowercase()) };
        let p = Pedido { atual: &atual, vizinhos: &vizinhos, titulo: titulo.as_deref(), data, midia: midia.as_deref() };
        let nomes = sugestao::montar(&p);
        if nomes.is_empty() {
            return;
        }
        let msg = Box::into_raw(Box::new((caminho, nomes)));
        unsafe {
            if PostMessageW(HWND(hwnd as *mut _), WM_APP_NOMES, WPARAM(0), LPARAM(msg as isize)).is_err() {
                drop(Box::from_raw(msg));
            }
        }
    });
}

pub fn chegaram(msg: Box<(String, Vec<String>)>) {
    let (caminho, nomes) = *msg;
    if let Some(c) = caixa().as_mut().filter(|c| c.caminho == caminho) {
        c.nomes = nomes;
        crate::invalidate();
    }
}

/// a caixa aberta agora: onde ela está e quantas linhas tem
fn aberta() -> Option<(RectF, usize)> {
    if s().rename_idx < 0 {
        return None;
    }
    let item = s().items.get(s().rename_idx as usize)?;
    let n = caixa().as_ref().filter(|c| c.caminho == item.path).map_or(0, |c| c.nomes.len());
    if n == 0 {
        return None;
    }
    let campo = rename_rect();
    let mut rc = Default::default();
    unsafe {
        let _ = comum::windows::Win32::UI::WindowsAndMessaging::GetClientRect(s().hwnd, &mut rc);
    }
    let (largura, altura) = (rc.right as f32 / s().scale, rc.bottom as f32 / s().scale);
    let w = (campo.right - campo.left).max(240.0);
    let h = TOPO + n as f32 * LINHA + 6.0;
    let x = campo.left.min(largura - w - 6.0).max(6.0);
    let y = if campo.bottom + 4.0 + h > altura { campo.top - 4.0 - h } else { campo.bottom + 4.0 };
    Some((rf(x, y, x + w, y + h), n))
}

fn linha_em(p: Ponto) -> Option<usize> {
    let (r, n) = aberta()?;
    if !inr(&r, p) || p.y < r.top + TOPO {
        return None;
    }
    let k = ((p.y - r.top - TOPO) / LINHA) as usize;
    (k < n).then_some(k)
}

pub fn sobre(p: Ponto) -> bool {
    aberta().is_some_and(|(r, _)| inr(&r, p))
}

/// põe a sugestão `k` no campo (None: o nome de antes)
fn usar(k: Option<usize>) {
    let (nome, sel) = {
        let mut g = caixa();
        let Some(c) = g.as_mut() else { return };
        c.marcado = k;
        match k.and_then(|k| c.nomes.get(k)) {
            Some(n) => (format!("{n}{}", c.extensao), n.encode_utf16().count() as i32),
            None => (c.original.clone(), c.original.strip_suffix(c.extensao.as_str()).unwrap_or(&c.original).encode_utf16().count() as i32),
        }
    };
    s().rename.set_text(&nome, false);
    s().rename.select(0, sel);
    crate::invalidate();
}

/// clique dentro da caixa (não encerra a edição)
pub fn clique(p: Ponto) -> bool {
    if !sobre(p) {
        return false;
    }
    if let Some(k) = linha_em(p) {
        usar(Some(k));
    }
    true
}

pub fn moveu(p: Ponto) {
    let Some(k) = linha_em(p) else { return };
    let mut g = caixa();
    if let Some(c) = g.as_mut().filter(|c| c.marcado != Some(k)) {
        c.marcado = Some(k);
        drop(g);
        crate::invalidate();
    }
}

/// setas para cima e para baixo escolhem
pub fn tecla(baixo: bool) -> bool {
    let Some((_, n)) = aberta() else { return false };
    let atual = caixa().as_ref().and_then(|c| c.marcado);
    let novo = match (atual, baixo) {
        (None, true) => Some(0),
        (Some(k), true) => Some((k + 1).min(n - 1)),
        (Some(0), false) | (None, false) => None,
        (Some(k), false) => Some(k - 1),
    };
    usar(novo);
    true
}

pub unsafe fn desenhar(rt: &ID2D1RenderTarget, pal: &Palette, b: &ID2D1SolidColorBrush) {
    let Some((r, _)) = aberta() else { return };
    let (nomes, marcado) = match caixa().as_ref() {
        Some(c) => (c.nomes.clone(), c.marcado),
        None => return,
    };
    let fundo = if s().dark { col(0.20, 0.20, 0.21, 0.98) } else { col(0.97, 0.97, 0.97, 0.98) };
    fill_rr(rt, b, rf(r.left + 1.0, r.top + 3.0, r.right + 1.0, r.bottom + 3.0), 9.0, col(0.0, 0.0, 0.0, 0.18));
    fill_rr(rt, b, r, 9.0, fundo);
    stroke_rr(rt, b, r, 9.0, col(pal.text.r, pal.text.g, pal.text.b, 0.14), 1.0);
    let (Ok(fraco), Ok(forte), Ok(branco)) = (rt.CreateSolidColorBrush(&pal.text2, None), rt.CreateSolidColorBrush(&pal.text, None), rt.CreateSolidColorBrush(&col(1.0, 1.0, 1.0, 1.0), None)) else { return };
    let (Ok(fraco), Ok(forte), Ok(branco)) = (fraco.cast::<ID2D1Brush>(), forte.cast::<ID2D1Brush>(), branco.cast::<ID2D1Brush>()) else { return };
    let tf = s().f.header_l.clone();
    let tf_nome = s().f.rename.clone();
    text(rt, &tr("Sugeridos"), &tf, rf(r.left + 8.0, r.top + 2.0, r.right - 8.0, r.top + TOPO), &fraco);
    for (k, n) in nomes.iter().enumerate() {
        let y = r.top + TOPO + k as f32 * LINHA;
        let on = marcado == Some(k);
        if on {
            fill_rr(rt, b, rf(r.left + 4.0, y + 1.0, r.right - 4.0, y + LINHA - 1.0), 5.0, pal.accent);
        }
        text(rt, n, &tf_nome, rf(r.left + 10.0, y + 2.0, r.right - 8.0, y + LINHA - 2.0), if on { &branco } else { &forte });
    }
}
