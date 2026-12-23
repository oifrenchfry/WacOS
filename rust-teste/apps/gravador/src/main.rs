//! Gravador (o Voice Memos do macOS): grava do microfone, lista as gravações, toca com a forma de onda, renomeia,
//! apara (numa cópia), exporta e apaga (para a Lixeira). Cada gravação é um .wav em %APPDATA%\Shell\gravacoes.
//!
//!   WacOSVoiceMemos [--dados <pasta>] [--foto saida.png]
#![windows_subsystem = "windows"]

mod audio;
mod wav;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use audio::{Gravacao, Tocador};
use comum::app2d::{self, *};
use comum::windows::core::PCWSTR;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use wav::{duracao, Formato};

const BARRA: f32 = 52.0;
const LADO: f32 = 280.0;
const LINHA: f32 = 52.0;
const TIMER: usize = 1;
const WM_FIELDLOST: u32 = WM_APP + 77;

#[derive(Clone, Copy)]
enum Alvo {
    Item(usize),
    Gravar,
    PausarGravacao,
    Concluir,
    Tocar,
    Voltar15,
    Avancar15,
    Nome,
    Onda,
    Aparar,
    SalvarCorte,
    CancelarCorte,
    Exportar,
    Apagar,
}

struct Item {
    arquivo: PathBuf,
    nome: String,
    segundos: f64,
    /// minutos desde 1970
    quando: i64,
}

struct Aberta {
    arquivo: PathBuf,
    pcm: Arc<Vec<u8>>,
    formato: Formato,
    picos: Vec<f32>,
    /// byte onde o play começa
    pos: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Arrasto {
    Nada,
    Cursor,
    Inicio,
    Fim,
}

struct App {
    pasta: PathBuf,
    itens: Vec<Item>,
    sel: usize,
    aberta: Option<Aberta>,
    gravacao: Option<Gravacao>,
    tocador: Option<Tocador>,
    /// Some((começo, fim)) em frações: aparando
    corte: Option<(f32, f32)>,
    arrasto: Arrasto,
    onda: RectF,
    scroll: f32,
    hits: Vec<(Alvo, RectF)>,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}

fn titulo() -> String {
    tr("Gravador")
}
fn avisar(t: &str) {
    message_box(t, &titulo(), MB_OK | MB_ICONWARNING);
}

/// (formato, começo dos dados, bytes de dados) lendo só o começo do arquivo
fn examinar(p: &Path) -> Option<(Formato, usize, usize)> {
    let mut f = std::fs::File::open(p).ok()?;
    let tam = f.metadata().ok()?.len() as usize;
    let mut b = vec![0u8; 4096.min(tam)];
    f.read_exact(&mut b).ok()?;
    wav::ler(&b, tam)
}

fn listar() {
    let mut v = Vec::new();
    for e in std::fs::read_dir(&a().pasta).into_iter().flatten().flatten() {
        let p = e.path();
        if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")) {
            continue;
        }
        let Some((f, _, n)) = examinar(&p) else { continue };
        let quando = e
            .metadata()
            .ok()
            .and_then(|m| m.created().or_else(|_| m.modified()).ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64 / 60)
            .unwrap_or(0);
        let nome = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        v.push(Item { arquivo: p, nome, segundos: f.segundos(n), quando });
    }
    v.sort_by(|x, y| y.quando.cmp(&x.quando).then_with(|| y.nome.cmp(&x.nome)));
    a().itens = v;
}

fn abrir(arquivo: &Path) {
    a().tocador = None;
    a().corte = None;
    a().aberta = None;
    let Some(i) = a().itens.iter().position(|x| x.arquivo == arquivo) else { return };
    a().sel = i;
    let Some((formato, ini, n)) = examinar(arquivo) else { return };
    let Ok(dados) = std::fs::read(arquivo) else { return };
    let pcm: Vec<u8> = dados.get(ini..ini + n).map(<[u8]>::to_vec).unwrap_or_default();
    let picos = wav::picos(&pcm, 600);
    a().aberta = Some(Aberta { arquivo: arquivo.to_path_buf(), pcm: Arc::new(pcm), formato, picos, pos: 0 });
}

/// um nome livre na pasta: "Nova Gravação", "Nova Gravação 2"...
fn livre(base: &str) -> PathBuf {
    let base = wav::nome_de_arquivo(base);
    let base = if base.is_empty() { "Audio".to_string() } else { base };
    let mut p = a().pasta.join(format!("{base}.wav"));
    let mut n = 2;
    while p.exists() {
        p = a().pasta.join(format!("{base} {n}.wav"));
        n += 1;
    }
    p
}

fn gravar() {
    if a().gravacao.is_some() {
        return;
    }
    a().tocador = None;
    a().corte = None;
    match Gravacao::comecar(livre(&tr("Nova Gravação"))) {
        Ok(g) => {
            a().gravacao = Some(g);
            ligar_timer();
        }
        Err(()) => {
            let t = tr("Não foi possível gravar. Ligue um microfone e, nas Configurações do Windows, permita que apps da área de trabalho o usem. Abrir as configurações?");
            if message_box(&t, &titulo(), MB_OKCANCEL | MB_ICONWARNING) == IDOK {
                shell_open("ms-settings:privacy-microphone", None);
            }
        }
    }
}

fn concluir() {
    let Some(g) = a().gravacao.take() else { return };
    let falhou = g.estado.falhou.load(Ordering::SeqCst);
    let arquivo = g.terminar();
    listar();
    abrir(&arquivo);
    a().scroll = 0.0;
    if falhou {
        avisar(&tr("A gravação parou antes da hora: confira o espaço em disco."));
    }
}

fn ligar_timer() {
    unsafe {
        SetTimer(wnd(), TIMER, 50, None);
    }
}

fn tocar_de(byte: usize) {
    let Some(x) = &a().aberta else { return };
    a().tocador = None;
    match Tocador::tocar(x.pcm.clone(), x.formato, byte) {
        Some(t) => {
            a().tocador = Some(t);
            ligar_timer();
        }
        None => {
            if byte < x.pcm.len() {
                avisar(&tr("Não foi possível tocar o áudio. Confira a saída de som."));
            }
        }
    }
}

fn posicao() -> usize {
    match (&a().tocador, &a().aberta) {
        (Some(t), _) => t.posicao(),
        (None, Some(x)) => x.pos,
        _ => 0,
    }
}

fn alternar_play() {
    if a().gravacao.is_some() {
        return;
    }
    if let Some(t) = &mut a().tocador {
        t.pausar();
        if !t.pausado {
            ligar_timer();
        }
        return;
    }
    let Some(x) = &a().aberta else { return };
    let de = if x.pos >= x.pcm.len() { 0 } else { x.pos };
    tocar_de(de);
}

fn ir_para(byte: usize) {
    let Some(x) = &mut a().aberta else { return };
    let byte = byte.min(x.pcm.len());
    x.pos = byte - byte % x.formato.bloco();
    let p = x.pos;
    match &a().tocador {
        Some(t) if !t.pausado => tocar_de(p),
        _ => a().tocador = None,
    }
}

fn pular(s: f64) {
    let Some(x) = &a().aberta else { return };
    let delta = x.formato.byte(s.abs());
    let p = posicao();
    ir_para(if s < 0.0 { p.saturating_sub(delta) } else { p + delta });
}

fn renomear(novo: &str) {
    let novo = wav::nome_de_arquivo(novo);
    let Some(x) = &mut a().aberta else { return };
    let atual = x.arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if novo.is_empty() || novo == atual {
        return;
    }
    let destino = x.arquivo.with_file_name(format!("{novo}.wav"));
    // só a caixa mudou: é o mesmo arquivo no Windows
    if destino.exists() && !novo.eq_ignore_ascii_case(&atual) {
        avisar(&tr("Já existe uma gravação com esse nome."));
        return;
    }
    if std::fs::rename(&x.arquivo, &destino).is_err() {
        avisar(&tr("Não foi possível renomear a gravação."));
        return;
    }
    x.arquivo = destino.clone();
    listar();
    a().sel = a().itens.iter().position(|i| i.arquivo == destino).unwrap_or(0);
}

fn apagar() {
    a().tocador = None;
    let Some(x) = &a().aberta else { return };
    let arquivo = x.arquivo.clone();
    let nome = arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if message_box(&cf!(tr("Apagar \"%ls\"? O arquivo vai para a Lixeira."), nome), &titulo(), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    let mut de: Vec<u16> = w(&arquivo.to_string_lossy());
    de.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(de.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    if unsafe { SHFileOperationW(&mut op) } != 0 {
        avisar(&tr("Não foi possível apagar a gravação."));
    }
    let i = a().sel;
    a().aberta = None;
    listar();
    if let Some(p) = a().itens.get(i.min(a().itens.len().saturating_sub(1))).map(|x| x.arquivo.clone()) {
        abrir(&p);
    }
}

fn exportar() {
    let Some(x) = &a().aberta else { return };
    let arquivo = x.arquivo.clone();
    let nome = arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let Some(destino) = pick_file(true, &[("WAV (.wav)", "*.wav")], Some("wav"), Some(&nome)) else { return };
    if Path::new(&destino) != arquivo && std::fs::copy(&arquivo, &destino).is_err() {
        avisar(&tr("Não foi possível salvar o documento."));
    }
}

/// o trecho escolhido vira uma gravação nova; a original fica como está
fn salvar_corte() {
    let (Some(x), Some((de, ate))) = (&a().aberta, a().corte) else { return };
    let bloco = x.formato.bloco();
    let byte = |f: f32| {
        let b = (x.pcm.len() as f64 * f as f64) as usize;
        (b - b % bloco).min(x.pcm.len())
    };
    let trecho = &x.pcm[byte(de)..byte(ate)];
    if trecho.is_empty() {
        return;
    }
    let base = x.arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let destino = livre(&format!("{base} ({})", tr("aparada")));
    let mut dados = wav::cabecalho(x.formato, trecho.len()).to_vec();
    dados.extend_from_slice(trecho);
    if comum::ajustes::gravar_texto_atomico_sem_trava(&destino, &dados).is_err() {
        avisar(&tr("Não foi possível salvar o documento."));
        return;
    }
    listar();
    abrir(&destino);
}

fn quando(m: i64) -> String {
    due_text(m, true)
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    let dark = dark();
    let sz = size();
    let tinta = if dark { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if dark { rgb(152, 152, 157, 1.0) } else { rgb(120, 120, 128, 1.0) };
    let fio = if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) };
    let vermelho = rgb(255, 59, 48, 1.0);
    let branco = rgb(255, 255, 255, 1.0);
    clear(if dark { rgb(30, 30, 30, 1.0) } else { rgb(255, 255, 255, 1.0) });
    let icones = fmt_full(15.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(&icon_family()));
    let centro = fmt_wa(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);

    // lista
    fill(rf(0.0, 0.0, LADO, sz.height), sidebar_color(), 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, sz.height), fio, 0.0);
    let base_lista = sz.height - 84.0;
    push_clip(rf(0.0, BARRA, LADO, base_lista));
    let nome_f = fmt_w(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let sub_f = fmt(11.5);
    let dir_f = fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    let gravando = a().gravacao.as_ref().map(|g| g.arquivo.clone());
    let mut y = BARRA + 4.0 - a().scroll;
    for (i, it) in a().itens.iter().enumerate() {
        if Some(&it.arquivo) == gravando.as_ref() {
            continue;
        }
        if y + LINHA > BARRA && y < base_lista {
            let r = rf(8.0, y, LADO - 8.0, y + LINHA - 2.0);
            let sel = a().gravacao.is_none() && a().aberta.as_ref().is_some_and(|x| x.arquivo == it.arquivo);
            if sel {
                fill(r, kit::destaque(), 8.0);
            }
            let (t1, t2) = if sel { (branco, rgb(255, 255, 255, 0.8)) } else { (tinta, cinza) };
            text(&it.nome, &nome_f, rf(r.left + 10.0, y + 6.0, r.right - 8.0, y + 26.0), t1);
            text(&quando(it.quando), &sub_f, rf(r.left + 10.0, y + 27.0, r.right - 60.0, y + 45.0), t2);
            text(&duracao(it.segundos), &dir_f, rf(r.right - 60.0, y + 27.0, r.right - 10.0, y + 45.0), t2);
            a().hits.push((Alvo::Item(i), rf(r.left, r.top.max(BARRA), r.right, r.bottom.min(base_lista))));
        }
        y += LINHA;
    }
    pop_clip();
    if a().itens.is_empty() && a().gravacao.is_none() {
        text(&tr("Nenhuma gravação"), &centro, rf(0.0, BARRA, LADO, base_lista), cinza);
    }
    fill(rf(0.0, base_lista, LADO, base_lista + 0.5), fio, 0.0);
    let cg = pt(LADO / 2.0, sz.height - 42.0);
    circle(cg, 27.0, cinza, false, 2.5);
    if a().gravacao.is_some() {
        fill(rf(cg.x - 11.0, cg.y - 11.0, cg.x + 11.0, cg.y + 11.0), vermelho, 5.0);
    } else {
        circle(cg, 22.0, vermelho, true, 0.0);
    }
    a().hits.push((if a().gravacao.is_some() { Alvo::Concluir } else { Alvo::Gravar }, rf(cg.x - 30.0, cg.y - 30.0, cg.x + 30.0, cg.y + 30.0)));
    text(&titulo(), &fmt_w(13.0, DWRITE_FONT_WEIGHT_BOLD), rf(if bar() > 0.0 { 92.0 } else { 16.0 }, 0.0, LADO - 8.0, BARRA), tinta);

    // lado direito
    let (x0, x1) = (LADO + 28.0, sz.width - 28.0);
    let meio = (LADO + sz.width) / 2.0;
    let onda = rf(x0, BARRA + 80.0, x1, (sz.height - 150.0).max(BARRA + 140.0));
    a().onda = onda;
    let cy = (onda.top + onda.bottom) / 2.0;
    let alt = (onda.bottom - onda.top) / 2.0 - 4.0;
    let fundo = if dark { rgb(44, 44, 46, 1.0) } else { rgb(246, 246, 248, 1.0) };
    let titulo_f = fmt_wa(20.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let relogio = fmt_wa(34.0, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_TEXT_ALIGNMENT_CENTER);
    let yb = sz.height - 56.0;
    let botao = |x: f32, raio: f32, ic: &str, alvo: Alvo, cor: Cor, cheio: bool| {
        let r = rf(x - raio, yb - raio, x + raio, yb + raio);
        if cheio {
            circle(pt(x, yb), raio, kit::destaque(), true, 0.0);
        } else {
            circle(pt(x, yb), raio, fio, true, 0.0);
        }
        text(ic, &icones, r, cor);
        a().hits.push((alvo, r));
    };

    if let Some(g) = &a().gravacao {
        let pausada = g.estado.pausada.load(Ordering::SeqCst);
        text(&g.arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), &titulo_f, rf(x0, BARRA + 4.0, x1, BARRA + 36.0), tinta);
        text(&if pausada { tr("Em pausa") } else { tr("Gravando…") }, &centro, rf(x0, BARRA + 38.0, x1, BARRA + 58.0), if pausada { cinza } else { vermelho });
        fill(onda, fundo, 12.0);
        let picos = g.estado.picos.lock().unwrap_or_else(|e| e.into_inner());
        // as mais novas na borda direita do meio, como o Gravador do Mac
        let passo = 4.0;
        let n = (((onda.right - onda.left) / 2.0 - 8.0) / passo).max(0.0) as usize;
        for (k, p) in picos.iter().rev().take(n * 2).enumerate() {
            let x = meio - k as f32 * passo;
            if x < onda.left + 8.0 {
                break;
            }
            let h_ = (p.sqrt() * alt).max(1.0);
            line(pt(x, cy - h_), pt(x, cy + h_), vermelho, 2.0);
        }
        drop(picos);
        line(pt(meio + 3.0, onda.top + 8.0), pt(meio + 3.0, onda.bottom - 8.0), vermelho, 1.0);
        text(&duracao(g.segundos()), &relogio, rf(x0, onda.bottom + 6.0, x1, onda.bottom + 56.0), tinta);
        botao(meio - 40.0, 22.0, if pausada { "\u{E7C8}" } else { "\u{E769}" }, Alvo::PausarGravacao, if pausada { vermelho } else { tinta }, false);
        let feito = tr("Concluir");
        let larg = text_w(&centro, &feito) + 36.0;
        let r = rf(meio - 6.0, yb - 18.0, meio - 6.0 + larg, yb + 18.0);
        fill(r, kit::destaque(), 18.0);
        text(&feito, &centro, r, branco);
        a().hits.push((Alvo::Concluir, r));
    } else if let Some(x) = &a().aberta {
        let item = a().itens.iter().find(|i| i.arquivo == x.arquivo);
        let nome = x.arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let nr = rf(x0, BARRA + 4.0, x1, BARRA + 36.0);
        if app2d::s().field.h.0.is_null() {
            text(&nome, &titulo_f, nr, tinta);
        }
        a().hits.push((Alvo::Nome, nr));
        if let Some(it) = item {
            text(&quando(it.quando), &centro, rf(x0, BARRA + 38.0, x1, BARRA + 58.0), cinza);
        }
        fill(onda, fundo, 12.0);
        let total = x.pcm.len().max(1);
        let pos = posicao();
        let frac = pos as f32 / total as f32;
        let (e, d) = (onda.left + 10.0, onda.right - 10.0);
        let barras = (((d - e) / 4.0) as usize).max(1);
        let n = x.picos.len();
        for k in 0..barras.min(n.max(1)) {
            if n == 0 {
                break;
            }
            let largura = barras.min(n);
            let (i0, i1) = (k * n / largura, ((k + 1) * n / largura).max(k * n / largura + 1));
            let p = x.picos[i0..i1.min(n)].iter().cloned().fold(0.0f32, f32::max);
            let f = (k as f32 + 0.5) / largura as f32;
            let px = e + f * (d - e);
            let h_ = (p.sqrt() * alt).max(1.0);
            let fora = a().corte.is_some_and(|(de, ate)| f < de || f > ate);
            let cor = if fora { rgb(150, 150, 150, 0.35) } else if a().corte.is_none() && f <= frac { kit::destaque() } else { cinza };
            line(pt(px, cy - h_), pt(px, cy + h_), cor, 2.0);
        }
        if let Some((de, ate)) = a().corte {
            let amarelo = rgb(255, 204, 0, 1.0);
            for f in [de, ate] {
                let px = e + f * (d - e);
                fill(rf(px - 3.0, onda.top, px + 3.0, onda.bottom), amarelo, 3.0);
            }
        }
        let cx = e + frac * (d - e);
        line(pt(cx, onda.top + 4.0), pt(cx, onda.bottom - 4.0), kit::destaque(), 2.0);
        a().hits.push((Alvo::Onda, onda));
        let t = format!("{} / {}", duracao(x.formato.segundos(pos)), duracao(x.formato.segundos(x.pcm.len())));
        text(&t, &relogio, rf(x0, onda.bottom + 6.0, x1, onda.bottom + 56.0), tinta);
        if let Some((de, ate)) = a().corte {
            let seg = x.formato.segundos(x.pcm.len()) * (ate - de) as f64;
            let salvar = cf!(tr("Salvar Cópia (%ls)"), duracao(seg));
            let cancelar = tr("Cancelar");
            let (l1, l2) = (text_w(&centro, &cancelar) + 32.0, text_w(&centro, &salvar) + 32.0);
            let r1 = rf(meio - (l1 + l2 + 10.0) / 2.0, yb - 18.0, meio - (l1 + l2 + 10.0) / 2.0 + l1, yb + 18.0);
            let r2 = rf(r1.right + 10.0, yb - 18.0, r1.right + 10.0 + l2, yb + 18.0);
            fill(r1, fio, 18.0);
            text(&cancelar, &centro, r1, tinta);
            fill(r2, kit::destaque(), 18.0);
            text(&salvar, &centro, r2, branco);
            a().hits.push((Alvo::CancelarCorte, r1));
            a().hits.push((Alvo::SalvarCorte, r2));
        } else {
            let tocando = a().tocador.as_ref().is_some_and(|t| !t.pausado);
            botao(meio - 72.0, 20.0, "\u{ED3C}", Alvo::Voltar15, tinta, false);
            botao(meio, 26.0, if tocando { "\u{E769}" } else { "\u{E768}" }, Alvo::Tocar, branco, true);
            botao(meio + 72.0, 20.0, "\u{ED3D}", Alvo::Avancar15, tinta, false);
        }
        // barra de cima: aparar, exportar, apagar
        for (i, (ic, alvo)) in [("\u{E74D}", Alvo::Apagar), ("\u{EDE1}", Alvo::Exportar), ("\u{E8C6}", Alvo::Aparar)].into_iter().enumerate() {
            let r = rf(sz.width - 44.0 - i as f32 * 40.0, 10.0, sz.width - 12.0 - i as f32 * 40.0, 42.0);
            glass_button(r, dark, false);
            text(ic, &icones, r, tinta);
            a().hits.push((alvo, r));
            bar_button(r);
        }
    } else {
        text(&tr("Clique no botão vermelho para gravar"), &centro, rf(LADO, 0.0, sz.width, sz.height), cinza);
    }
    end_paint();
}

/// a fração (0..1) da onda na posição x
fn fracao(x: f32) -> f32 {
    let r = a().onda;
    ((x - r.left - 10.0) / (r.right - r.left - 20.0).max(1.0)).clamp(0.0, 1.0)
}

fn arrastar(x: f32) {
    let f = fracao(x);
    match a().arrasto {
        Arrasto::Cursor => {
            let Some(total) = a().aberta.as_ref().map(|x| x.pcm.len()) else { return };
            ir_para((total as f64 * f as f64) as usize);
        }
        Arrasto::Inicio => {
            if let Some((de, ate)) = &mut a().corte {
                *de = f.min(*ate - 0.01).max(0.0);
            }
        }
        Arrasto::Fim => {
            if let Some((de, ate)) = &mut a().corte {
                *ate = f.max(*de + 0.01).min(1.0);
            }
        }
        Arrasto::Nada => {}
    }
}

fn acao(al: Alvo, r: RectF, x: f32) {
    match al {
        Alvo::Item(i) => {
            if a().gravacao.is_none() {
                if let Some(p) = a().itens.get(i).map(|x| x.arquivo.clone()) {
                    abrir(&p);
                }
            }
        }
        Alvo::Gravar => gravar(),
        Alvo::Concluir => concluir(),
        Alvo::PausarGravacao => {
            if let Some(g) = &a().gravacao {
                g.estado.pausada.fetch_xor(true, Ordering::SeqCst);
            }
        }
        Alvo::Tocar => alternar_play(),
        Alvo::Voltar15 => pular(-15.0),
        Alvo::Avancar15 => pular(15.0),
        Alvo::Nome => {
            let Some(p) = a().aberta.as_ref().map(|x| x.arquivo.clone()) else { return };
            let nome = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            field_open(r, &nome, 18.0, true, |t, key| {
                if key != VK_ESCAPE.0 as i32 {
                    renomear(&t);
                }
            });
        }
        Alvo::Onda => {
            a().arrasto = match a().corte {
                Some((de, ate)) => {
                    let f = fracao(x);
                    if (f - de).abs() <= (f - ate).abs() {
                        Arrasto::Inicio
                    } else {
                        Arrasto::Fim
                    }
                }
                None => Arrasto::Cursor,
            };
            arrastar(x);
            unsafe {
                SetCapture(wnd());
            }
        }
        Alvo::Aparar => {
            a().tocador = None;
            a().corte = if a().corte.is_some() { None } else { Some((0.0, 1.0)) };
        }
        Alvo::SalvarCorte => salvar_corte(),
        Alvo::CancelarCorte => a().corte = None,
        Alvo::Exportar => exportar(),
        Alvo::Apagar => apagar(),
    }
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
                mm.ptMinTrackSize = POINT { x: (680.0 * s_) as i32, y: (420.0 * s_) as i32 };
                return LRESULT(0);
            }
            WM_CTLCOLOREDIT => {
                return field_colors(comum::windows::Win32::Graphics::Gdi::HDC(w_.0 as *mut _), if dark() { colorref(30, 30, 30) } else { colorref(255, 255, 255) });
            }
            WM_FIELDLOST => {
                let fh = app2d::s().field.h;
                if !fh.0.is_null() && GetFocus() != fh {
                    field_close();
                }
                return LRESULT(0);
            }
            WM_TIMER => {
                if w_.0 == TIMER {
                    if let Some(t) = &a().tocador {
                        if t.acabou() {
                            a().tocador = None;
                            if let Some(x) = &mut a().aberta {
                                x.pos = x.pcm.len();
                            }
                        } else {
                            let p = t.posicao();
                            if let Some(x) = &mut a().aberta {
                                x.pos = p;
                            }
                        }
                    }
                    if a().gravacao.as_ref().is_some_and(|g| g.estado.falhou.load(Ordering::SeqCst)) {
                        concluir();
                    }
                    if a().gravacao.is_none() && a().tocador.as_ref().is_none_or(|t| t.pausado) {
                        let _ = KillTimer(h, TIMER);
                    }
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let mx = (a().itens.len() as f32 * LINHA + 8.0 - (size().height - 84.0 - BARRA)).max(0.0);
                a().scroll = (a().scroll - wheel_delta(w_) / 120.0 * LINHA).clamp(0.0, mx);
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
                if let Some((al, r)) = alvo {
                    acao(al, r, x);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if a().arrasto != Arrasto::Nada {
                    arrastar(get_x_lparam(l) as f32 / sc());
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                if a().arrasto != Arrasto::Nada {
                    a().arrasto = Arrasto::Nada;
                    if m == WM_LBUTTONUP {
                        let _ = ReleaseCapture();
                    }
                }
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u16;
                if ctrl && k == 'N' as u16 {
                    gravar();
                } else if ctrl && k == 'W' as u16 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if k == VK_SPACE.0 {
                    alternar_play();
                } else if k == VK_LEFT.0 {
                    pular(-5.0);
                } else if k == VK_RIGHT.0 {
                    pular(5.0);
                } else if k == VK_ESCAPE.0 {
                    a().corte = None;
                } else if k == VK_DELETE.0 && a().gravacao.is_none() {
                    apagar();
                } else if (k == VK_UP.0 || k == VK_DOWN.0) && a().gravacao.is_none() && !a().itens.is_empty() {
                    let i = (a().sel as i32 + if k == VK_UP.0 { -1 } else { 1 }).clamp(0, a().itens.len() as i32 - 1) as usize;
                    let p = a().itens[i].arquivo.clone();
                    abrir(&p);
                }
                invalidate();
                return LRESULT(0);
            }
            // fechar no meio de uma gravação guarda o que foi gravado
            WM_CLOSE => {
                if let Some(g) = a().gravacao.take() {
                    g.terminar();
                }
                a().tocador = None;
                return DefWindowProcW(h, m, w_, l);
            }
            WM_QUERYENDSESSION => {
                if let Some(g) = a().gravacao.take() {
                    g.terminar();
                }
                return LRESULT(1);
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
    let pasta = arg_valor("--dados").map(PathBuf::from).unwrap_or_else(|| data_path("gravacoes"));
    let _ = std::fs::create_dir_all(&pasta);
    *A.get() = Some(App {
        pasta,
        itens: Vec::new(),
        sel: 0,
        aberta: None,
        gravacao: None,
        tocador: None,
        corte: None,
        arrasto: Arrasto::Nada,
        onda: rf(0.0, 0.0, 1.0, 1.0),
        scroll: 0.0,
        hits: Vec::new(),
    });
    listar();
    if let Some(p) = a().itens.first().map(|x| x.arquivo.clone()) {
        abrir(&p);
    }
    set_bar_wanted(BARRA);
    let Some(h) = create_main("WacOSVoiceMemosJanela", &titulo(), proc_, 860, 560) else { std::process::exit(1) };
    show(h, SW_SHOWNORMAL);
    std::process::exit(run());
}
