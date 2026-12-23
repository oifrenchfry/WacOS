//! Fontes, imagens, listas, buscar e substituir, importar e exportar, organizar e o padrão das notas novas.

use std::path::Path;

use comum::app2d::{message_box, pick_file};
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Graphics::Imaging::*;
use comum::windows::Win32::System::Com::*;
use comum::windows::Win32::UI::Controls::Dialogs::*;
use comum::windows::Win32::UI::Controls::RichEdit::*;
use comum::windows::Win32::UI::Shell::SHCreateStreamOnFileEx;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

use super::{a, criar, enviar, escala, marcar_suja, nota, por_rtf, salvar, salvar_indice, texto_de, tirar_rtf, Nova, CORES};

const EM_GETSEL_: u32 = 0x00B0;
const EM_SETSEL_: u32 = 0x00B1;
const EM_REPLACESEL_: u32 = 0x00C2;
const EM_SCROLLCARET_: u32 = 0x00B7;

// ---- fontes
pub fn escolher_fonte(h: HWND, edit: HWND) {
    let mut cf = CHARFORMAT2W::default();
    cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    enviar(edit, EM_GETCHARFORMAT, SCF_SELECTION as usize, &mut cf as *mut _ as isize);
    let pontos = (cf.Base.yHeight / 20).max(8);
    let mut lf = LOGFONTW { lfHeight: -((pontos as f32 * 96.0 / 72.0 * escala(h)) as i32), ..Default::default() };
    let n = cf.Base.szFaceName.iter().position(|&c| c == 0).unwrap_or(0).min(lf.lfFaceName.len() - 1);
    lf.lfFaceName[..n].copy_from_slice(&cf.Base.szFaceName[..n]);
    lf.lfWeight = if cf.Base.dwEffects.0 & CFE_BOLD.0 != 0 { 700 } else { 400 };
    lf.lfItalic = (cf.Base.dwEffects.0 & CFE_ITALIC.0 != 0) as u8;
    let mut d = CHOOSEFONTW {
        lStructSize: std::mem::size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: h,
        lpLogFont: &mut lf,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOSCRIPTSEL | CF_EFFECTS,
        rgbColors: cf.Base.crTextColor,
        ..Default::default()
    };
    if !unsafe { ChooseFontW(&mut d) }.as_bool() {
        return;
    }
    cf.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_BOLD | CFM_ITALIC | CFM_UNDERLINE | CFM_STRIKEOUT | CFM_COLOR;
    let mut ef = 0;
    if lf.lfWeight >= 600 {
        ef |= CFE_BOLD.0;
    }
    if lf.lfItalic != 0 {
        ef |= CFE_ITALIC.0;
    }
    if lf.lfUnderline != 0 {
        ef |= CFE_UNDERLINE.0;
    }
    if lf.lfStrikeOut != 0 {
        ef |= CFE_STRIKEOUT.0;
    }
    cf.Base.dwEffects = CFE_EFFECTS(ef);
    cf.Base.yHeight = d.iPointSize * 2;
    cf.Base.crTextColor = d.rgbColors;
    cf.Base.szFaceName = [0; 32];
    cf.Base.szFaceName.copy_from_slice(&lf.lfFaceName);
    enviar(edit, EM_SETCHARFORMAT, SCF_SELECTION as usize, &cf as *const _ as isize);
    marcar_suja(h);
}

// ---- imagens
fn tamanho_da_imagem(p: &Path) -> Option<(u32, u32)> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let caminho = wz(&p.to_string_lossy());
        let dec = wic.CreateDecoderFromFilename(pc(&caminho), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let quadro = dec.GetFrame(0).ok()?;
        let (mut l, mut a_) = (0, 0);
        quadro.GetSize(&mut l, &mut a_).ok()?;
        (l > 0 && a_ > 0).then_some((l, a_))
    }
}

pub fn e_imagem(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "bmp", "gif", "tif", "tiff"].contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// põe a imagem onde o cursor está, cabendo na largura da nota
pub fn inserir_imagem(h: HWND, edit: HWND, p: &Path) {
    let falhou = || {
        message_box(&tr("Não foi possível abrir o arquivo."), &tr("Notas Adesivas"), MB_OK | MB_ICONWARNING);
    };
    let grande = std::fs::metadata(p).map(|m| m.len() > 12 * 1024 * 1024).unwrap_or(true);
    let Some((l, alt)) = tamanho_da_imagem(p).filter(|_| !grande) else { return falhou() };
    let mut r = RECT::default();
    unsafe {
        let _ = GetClientRect(edit, &mut r);
    }
    let cabe = ((r.right as f32 / escala(h)) - 12.0).clamp(80.0, 600.0);
    let k = (cabe / l as f32).min(1.0);
    // HIMETRIC: 2540 por polegada de 96 px
    let himetric = |px: f32| (px * 2540.0 / 96.0) as i32;
    let caminho = wz(&p.to_string_lossy());
    let Ok(fluxo) = (unsafe { SHCreateStreamOnFileEx(pc(&caminho), (STGM_READ | STGM_SHARE_DENY_WRITE).0, 0, false, None) }) else { return falhou() };
    let alt_texto = wz("");
    let mut img = RICHEDIT_IMAGE_PARAMETERS {
        xWidth: himetric(l as f32 * k),
        yHeight: himetric(alt as f32 * k),
        Ascent: himetric(alt as f32 * k),
        Type: 0, // TA_BASELINE
        pwszAlternateText: pc(&alt_texto),
        pIStream: std::mem::ManuallyDrop::new(Some(fluxo)),
    };
    let r = enviar(edit, EM_INSERTIMAGE, 0, &mut img as *mut _ as isize);
    // o controle copiou os bytes: a referência é nossa para soltar
    let fluxo = img.pIStream;
    drop(std::mem::ManuallyDrop::into_inner(fluxo));
    if r != 0 {
        falhou();
    } else {
        marcar_suja(h);
    }
}

pub fn escolher_imagem(h: HWND, edit: HWND) {
    if let Some(p) = pick_file(false, &[("PNG, JPEG, BMP, GIF, TIFF", "*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff")], None, None) {
        inserir_imagem(h, edit, Path::new(&p));
    }
}

// ---- listas
fn paragrafo(edit: HWND) -> PARAFORMAT2 {
    let mut p = PARAFORMAT2::default();
    p.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
    enviar(edit, EM_GETPARAFORMAT, 0, &mut p as *mut _ as isize);
    p
}

/// liga ou desliga marcadores (numerada: false) ou números nos parágrafos escolhidos
pub fn lista(h: HWND, edit: HWND, numerada: bool) {
    let atual = paragrafo(edit);
    let tipo = if numerada { PFN_ARABIC } else { PFN_BULLET };
    let tirar = atual.Base.wNumbering == tipo;
    let mut p = PARAFORMAT2::default();
    p.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
    p.Base.dwMask = PFM_NUMBERING | PFM_NUMBERINGSTYLE | PFM_NUMBERINGTAB | PFM_NUMBERINGSTART | PFM_OFFSET | PFM_STARTINDENT;
    if !tirar {
        p.Base.wNumbering = tipo;
        p.wNumberingStyle = PFNS_PERIOD;
        p.wNumberingStart = 1;
        p.wNumberingTab = 300;
        p.Base.dxOffset = 300;
    }
    enviar(edit, EM_SETPARAFORMAT, 0, &p as *const _ as isize);
    marcar_suja(h);
}

/// Tab e Shift+Tab dentro de uma lista mudam o recuo. false: não era lista
pub fn recuar(h: HWND, edit: HWND, menos: bool) -> bool {
    let atual = paragrafo(edit);
    if atual.Base.wNumbering.0 == 0 {
        return false;
    }
    let mut p = PARAFORMAT2::default();
    p.Base.cbSize = std::mem::size_of::<PARAFORMAT2>() as u32;
    p.Base.dwMask = PFM_STARTINDENT;
    p.Base.dxStartIndent = (atual.Base.dxStartIndent + if menos { -360 } else { 360 }).clamp(0, 2880);
    enviar(edit, EM_SETPARAFORMAT, 0, &p as *const _ as isize);
    marcar_suja(h);
    true
}

// ---- buscar e substituir (a janela do Windows, sem travar as notas)
pub struct Busca {
    pub dlg: HWND,
    dados: Box<FINDREPLACEW>,
    _achar: Box<[u16; 256]>,
    _trocar: Box<[u16; 256]>,
}

pub fn mensagem_de_busca() -> u32 {
    unsafe { RegisterWindowMessageW(FINDMSGSTRINGW) }
}

pub fn abrir_busca(h: HWND) {
    if let Some(b) = &a().busca {
        unsafe {
            if IsWindow(b.dlg).as_bool() {
                let _ = SetForegroundWindow(b.dlg);
                return;
            }
        }
    }
    let mut achar = Box::new([0u16; 256]);
    let mut trocar = Box::new([0u16; 256]);
    let mut dados = Box::new(FINDREPLACEW {
        lStructSize: std::mem::size_of::<FINDREPLACEW>() as u32,
        hwndOwner: h,
        Flags: FR_DOWN | FR_HIDEUPDOWN | FR_HIDEWHOLEWORD,
        lpstrFindWhat: PWSTR(achar.as_mut_ptr()),
        lpstrReplaceWith: PWSTR(trocar.as_mut_ptr()),
        wFindWhatLen: 256,
        wReplaceWithLen: 256,
        ..Default::default()
    });
    let dlg = unsafe { ReplaceTextW(&mut *dados) };
    if !dlg.0.is_null() {
        a().busca = Some(Busca { dlg, dados, _achar: achar, _trocar: trocar });
    }
}

/// procura no RichEdit a partir de `de`; devolve o trecho (começo, fim)
fn procurar(edit: HWND, texto: PWSTR, maiusculas: bool, de: i32) -> Option<(i32, i32)> {
    let mut f = FINDTEXTEXW { chrg: CHARRANGE { cpMin: de, cpMax: -1 }, lpstrText: PCWSTR(texto.0), ..Default::default() };
    let flags = FR_DOWN.0 | if maiusculas { FR_MATCHCASE.0 } else { 0 };
    let r = enviar(edit, EM_FINDTEXTEXW, flags as usize, &mut f as *mut _ as isize);
    (r >= 0).then_some((f.chrgText.cpMin, f.chrgText.cpMax))
}

fn selecao(edit: HWND) -> (i32, i32) {
    let (mut i, mut f) = (0u32, 0u32);
    enviar(edit, EM_GETSEL_, &mut i as *mut u32 as usize, &mut f as *mut u32 as isize);
    (i as i32, f as i32)
}

fn escolher(h: HWND, edit: HWND, i: i32, f: i32) {
    unsafe {
        let _ = SetWindowPos(h, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
    }
    if nota(h).is_some_and(|n| n.recolhida) {
        super::recolher(h);
    }
    enviar(edit, EM_SETSEL_, i as usize, f as isize);
    enviar(edit, EM_SCROLLCARET_, 0, 0);
}

/// a próxima ocorrência nesta nota; acabando, segue para as outras e dá a volta
fn proxima(texto: PWSTR, maiusculas: bool) -> bool {
    let notas: Vec<(HWND, HWND)> = a().notas.iter().map(|n| (n.h, n.edit)).collect();
    let atual = notas.iter().position(|(h, _)| *h == a().ultima).unwrap_or(0);
    for k in 0..=notas.len() {
        let (h, edit) = notas[(atual + k) % notas.len()];
        let de = if k == 0 { selecao(edit).1 } else { 0 };
        if let Some((i, f)) = procurar(edit, texto, maiusculas, de) {
            a().ultima = h;
            escolher(h, edit, i, f);
            return true;
        }
    }
    false
}

pub fn tratar_busca(l: LPARAM) {
    let Some(b) = &a().busca else { return };
    let dados = unsafe { &*(l.0 as *const FINDREPLACEW) };
    if !std::ptr::eq(dados, &*b.dados) {
        return;
    }
    if dados.Flags.0 & FR_DIALOGTERM.0 != 0 {
        a().busca = None;
        return;
    }
    let (achar, trocar, maiusculas) = (dados.lpstrFindWhat, dados.lpstrReplaceWith, dados.Flags.0 & FR_MATCHCASE.0 != 0);
    let aviso = || {
        message_box(&tr("Não encontrado."), &tr("Notas Adesivas"), MB_OK | MB_ICONINFORMATION);
    };
    if dados.Flags.0 & FR_REPLACEALL.0 != 0 {
        let mut feitas = 0;
        for (h, edit) in a().notas.iter().filter(|n| !n.so_leitura).map(|n| (n.h, n.edit)).collect::<Vec<_>>() {
            let mut de = 0;
            while let Some((i, f)) = procurar(edit, achar, maiusculas, de) {
                enviar(edit, EM_SETSEL_, i as usize, f as isize);
                enviar(edit, EM_REPLACESEL_, 1, trocar.0 as isize);
                de = selecao(edit).1;
                feitas += 1;
                marcar_suja(h);
                if feitas > 10_000 {
                    break;
                }
            }
        }
        if feitas == 0 {
            aviso();
        }
        return;
    }
    if dados.Flags.0 & FR_REPLACE.0 != 0 {
        // troca o que está escolhido, se é o que se procura, e vai para o próximo
        let h = a().ultima;
        if let Some((edit, pode)) = nota(h).map(|n| (n.edit, !n.so_leitura)) {
            let (i, f) = selecao(edit);
            if pode && f > i && procurar(edit, achar, maiusculas, i) == Some((i, f)) {
                enviar(edit, EM_REPLACESEL_, 1, trocar.0 as isize);
                marcar_suja(h);
            }
        }
    }
    if !proxima(achar, maiusculas) {
        aviso();
    }
}

// ---- importar e exportar
pub fn importar(cor: usize) {
    let Some(p) = pick_file(false, &[("RTF, TXT", "*.rtf;*.txt")], None, None) else { return };
    let p = Path::new(&p);
    let Ok(dados) = std::fs::read(p) else {
        message_box(&tr("Não foi possível abrir o arquivo."), &tr("Notas Adesivas"), MB_OK | MB_ICONWARNING);
        return;
    };
    let id = a().proximo;
    a().proximo += 1;
    let Some(h) = criar(Nova { id, r: None, cor, flutua: false, translucida: false, recolhida: false }) else { return };
    let Some(edit) = nota(h).map(|n| n.edit) else { return };
    if dados.starts_with(b"{\\rtf") {
        por_rtf(edit, dados);
    } else {
        let t = String::from_utf8(dados.clone()).unwrap_or_else(|_| dados.iter().map(|&b| b as char).collect());
        let t = wz(t.trim_start_matches('\u{feff}'));
        enviar(edit, WM_SETTEXT, 0, t.as_ptr() as isize);
    }
    marcar_suja(h);
    salvar();
}

pub fn exportar(edit: HWND) {
    let nome = texto_de(edit).lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default().chars().filter(|c| !"\\/:*?\"<>|.".contains(*c) && !c.is_control()).take(40).collect::<String>();
    let nome = if nome.trim().is_empty() { tr("Notas Adesivas") } else { nome.trim().to_string() };
    let Some(destino) = pick_file(true, &[("RTF (.rtf)", "*.rtf"), ("TXT (.txt)", "*.txt")], Some("rtf"), Some(&nome)) else { return };
    let dados = if destino.to_lowercase().ends_with(".txt") {
        Some(texto_de(edit).replace('\r', "").replace('\n', "\r\n").into_bytes())
    } else {
        tirar_rtf(edit)
    };
    if !dados.is_some_and(|d| comum::ajustes::gravar_texto_atomico_sem_trava(Path::new(&destino), &d).is_ok()) {
        message_box(&tr("Não foi possível salvar o documento."), &tr("Notas Adesivas"), MB_OK | MB_ICONWARNING);
    }
}

// ---- organizar: em grade, na ordem pedida (0: cor, 1: título, 2: posição)
pub fn organizar(como: u32) {
    let mut v: Vec<(HWND, usize, String, i32, i32, i32, i32)> = a()
        .notas
        .iter()
        .map(|n| {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(n.h, &mut r);
            }
            (n.h, n.cor, texto_de(n.edit).trim_start().to_lowercase(), r.left, r.top, r.right - r.left, r.bottom - r.top)
        })
        .collect();
    match como {
        0 => v.sort_by_key(|x| x.1),
        1 => v.sort_by(|x, y| x.2.cmp(&y.2)),
        _ => v.sort_by_key(|x| (x.4, x.3)),
    }
    let Some(&(primeira, ..)) = v.first() else { return };
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromWindow(primeira, MONITOR_DEFAULTTOPRIMARY), &mut mi);
    }
    let w_ = mi.rcWork;
    let (mut x, mut y, mut linha) = (w_.left + 12, w_.top + 12, 0);
    for (h, _, _, _, _, larg, alt) in v {
        if x + larg > w_.right - 12 && x > w_.left + 12 {
            x = w_.left + 12;
            y += linha + 8;
            linha = 0;
        }
        unsafe {
            let _ = SetWindowPos(h, HWND_TOP, x, y.min(w_.bottom - 40), larg, alt, SWP_NOACTIVATE);
        }
        x += larg + 8;
        linha = linha.max(alt);
    }
    salvar_indice();
}

// ---- o padrão das notas novas: cor, flutuar, translúcida, tamanho e fonte
pub struct Padrao {
    pub flutua: bool,
    pub translucida: bool,
    pub tamanho: i32,
    pub fonte: String,
}

pub fn padrao() -> Padrao {
    let t = std::fs::read_to_string(a().pasta.join("padrao.txt")).unwrap_or_default();
    let v: Vec<&str> = t.trim_end().split('\t').collect();
    let n = |i: usize| v.get(i).and_then(|x| x.parse::<i32>().ok()).unwrap_or(0);
    Padrao {
        flutua: n(1) == 1,
        translucida: n(2) == 1,
        tamanho: if (8..=72).contains(&n(3)) { n(3) } else { 12 },
        fonte: v.get(4).map(|s| s.to_string()).unwrap_or_default(),
    }
}

/// a cor das notas novas, se a pessoa escolheu um padrão
pub fn cor_padrao() -> Option<usize> {
    let t = std::fs::read_to_string(a().pasta.join("padrao.txt")).ok()?;
    Some(t.split('\t').next()?.parse::<usize>().ok()?.min(CORES.len() - 1))
}

pub fn usar_como_padrao(h: HWND) {
    let Some(n) = nota(h) else { return };
    let mut cf = CHARFORMAT2W::default();
    cf.Base.cbSize = std::mem::size_of::<CHARFORMAT2W>() as u32;
    enviar(n.edit, EM_GETCHARFORMAT, SCF_SELECTION as usize, &mut cf as *mut _ as isize);
    let fim = cf.Base.szFaceName.iter().position(|&c| c == 0).unwrap_or(cf.Base.szFaceName.len());
    let fonte = String::from_utf16_lossy(&cf.Base.szFaceName[..fim]);
    let linha = format!("{}\t{}\t{}\t{}\t{}", n.cor, n.flutua as u8, n.translucida as u8, cf.Base.yHeight / 20, fonte);
    let _ = std::fs::write(a().pasta.join("padrao.txt"), linha);
}
