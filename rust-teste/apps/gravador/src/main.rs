//! Gravador (o Voice Memos do macOS): grava do microfone, lista as gravações (com pastas, favoritas e busca), toca
//! com a forma de onda em outra velocidade, pulando silêncios ou realçada, substitui um trecho, apara (numa cópia),
//! duplica, transcreve, exporta e apaga (para a Lixeira). Cada gravação é um .wav em %APPDATA%\Shell\gravacoes.
//!
//!   WacOSVoiceMemos [--dados <pasta>] [--foto saida.png]
#![windows_subsystem = "windows"]

mod audio;
mod biblioteca;
mod efeitos;
mod transcrever;
mod wav;

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Arc;

use audio::{Gravacao, Tocador};
use biblioteca::Ajustes;
use comum::app2d::{self, *};
use comum::windows::core::PCWSTR;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::Direct2D::Common::D2D_POINT_2F;
use comum::windows::Win32::Graphics::Gdi::ScreenToClient;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW};
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use wav::{duracao, Formato};

const WM_TRANSCRITO: u32 = WM_APP + 6;
/// o que a substituição grava antes de entrar por cima da original
const TRABALHO: &str = ".substituir.wav";
const VELOCIDADES: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
/// onde começa a lista, abaixo do seletor de pasta e da busca
const TOPO_LISTA: f32 = BARRA + 70.0;

const BARRA: f32 = 52.0;
const LADO: f32 = 280.0;
const LINHA: f32 = 52.0;
/// quantos segundos cabem na onda grande
const JANELA: f64 = 8.0;
const TIMER: usize = 1;
const WM_FIELDLOST: u32 = WM_APP + 77;

#[derive(Clone, Copy)]
enum Alvo {
    Item(usize),
    Gravar,
    PausarGravacao,
    Concluir,
    Tocar,
    Vista,
    Busca,
    Voltar15,
    Avancar15,
    Nome,
    Onda,
    /// a onda grande, que corre sob o cursor
    Rolo,
    Aparar,
    SalvarCorte,
    CancelarCorte,
    Exportar,
    Apagar,
    Substituir,
    Opcoes,
    Favorita,
    Transcricao,
}

struct Item {
    arquivo: PathBuf,
    nome: String,
    segundos: f64,
    /// minutos desde 1970
    quando: i64,
    pasta: String,
    favorita: bool,
    /// a transcrição em minúsculas, para a busca
    texto: String,
}

struct Aberta {
    arquivo: PathBuf,
    pcm: Arc<Vec<u8>>,
    formato: Formato,
    picos: Vec<f32>,
    /// byte onde o play começa (no original)
    pos: usize,
    ajustes: Ajustes,
    /// o som já com os ajustes (feito no primeiro play)
    faixa: Option<(Arc<Vec<u8>>, efeitos::Mapa)>,
    transcricao: Option<String>,
}

/// o que a lista mostra
#[derive(Clone, PartialEq)]
enum Vista {
    Todas,
    Favoritas,
    Pasta(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Arrasto {
    Nada,
    Cursor,
    /// arrastando a onda grande: (x onde começou, byte que estava no meio)
    Rolar(f32, usize),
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
    vista: Vista,
    busca: String,
    /// (a gravação, o byte dela onde a nova entra)
    substituindo: Option<(PathBuf, usize)>,
    transcrevendo: std::collections::HashSet<PathBuf>,
    ver_texto: bool,
    rolagem_texto: f32,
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
    for (p, pasta) in biblioteca::arquivos(&a().pasta) {
        let Some((f, _, n)) = examinar(&p) else { continue };
        let quando = std::fs::metadata(&p)
            .ok()
            .and_then(|m| m.created().or_else(|_| m.modified()).ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64 / 60)
            .unwrap_or(0);
        let nome = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let favorita = biblioteca::ajustes(&p).favorita;
        let texto = std::fs::read_to_string(p.with_extension("txt")).unwrap_or_default().to_lowercase();
        v.push(Item { arquivo: p, nome, segundos: f.segundos(n), quando, pasta, favorita, texto });
    }
    v.sort_by(|x, y| y.quando.cmp(&x.quando).then_with(|| y.nome.cmp(&x.nome)));
    a().itens = v;
}

/// os índices que a vista e a busca deixam na lista
fn visiveis() -> Vec<usize> {
    let s = a();
    let q = s.busca.to_lowercase();
    s.itens
        .iter()
        .enumerate()
        .filter(|(_, it)| match &s.vista {
            Vista::Todas => true,
            Vista::Favoritas => it.favorita,
            Vista::Pasta(p) => &it.pasta == p,
        })
        .filter(|(_, it)| q.is_empty() || it.nome.to_lowercase().contains(&q) || it.texto.contains(&q))
        .map(|(i, _)| i)
        .collect()
}

fn abrir(arquivo: &Path) {
    a().tocador = None;
    a().corte = None;
    a().aberta = None;
    a().rolagem_texto = 0.0;
    let Some(i) = a().itens.iter().position(|x| x.arquivo == arquivo) else { return };
    a().sel = i;
    let Some((formato, ini, n)) = examinar(arquivo) else { return };
    let Ok(dados) = std::fs::read(arquivo) else { return };
    let pcm: Vec<u8> = dados.get(ini..ini + n).map(<[u8]>::to_vec).unwrap_or_default();
    let picos = wav::picos(&pcm, 600);
    let ajustes = biblioteca::ajustes(arquivo);
    let transcricao = std::fs::read_to_string(arquivo.with_extension("txt")).ok();
    a().aberta = Some(Aberta { arquivo: arquivo.to_path_buf(), pcm: Arc::new(pcm), formato, picos, pos: 0, ajustes, faixa: None, transcricao });
}

/// a primeira gravação à vista, ou nenhuma
fn abrir_primeira() {
    match visiveis().first().map(|&i| a().itens[i].arquivo.clone()) {
        Some(p) => abrir(&p),
        None => {
            a().tocador = None;
            a().aberta = None;
        }
    }
}

/// um nome livre na pasta da vista, para uma gravação nova
fn livre(base: &str) -> PathBuf {
    let dir = match &a().vista {
        Vista::Pasta(p) => a().pasta.join(p),
        _ => a().pasta.clone(),
    };
    livre_em(&dir, base)
}

/// ao lado de uma gravação que já existe (cópia, corte, sobra), o nome tem de estar livre na pasta dela
fn livre_ao_lado(arquivo: &Path, base: &str) -> PathBuf {
    livre_em(arquivo.parent().unwrap_or(&a().pasta), base)
}

/// um nome livre na pasta: "Nova Gravação", "Nova Gravação 2"...
fn livre_em(dir: &Path, base: &str) -> PathBuf {
    let base = wav::nome_de_arquivo(base);
    let base = if base.is_empty() { "Audio".to_string() } else { base };
    let mut p = dir.join(format!("{base}.wav"));
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{base} {n}.wav"));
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
    a().busca.clear();
    comecar(livre(&tr("Nova Gravação")));
}

fn comecar(arquivo: PathBuf) -> bool {
    match Gravacao::comecar(arquivo) {
        Ok(g) => {
            a().gravacao = Some(g);
            ligar_timer();
            true
        }
        Err(()) => {
            let t = tr("Não foi possível gravar. Ligue um microfone e, nas Configurações do Windows, permita que apps da área de trabalho o usem. Abrir as configurações?");
            if message_box(&t, &titulo(), MB_OKCANCEL | MB_ICONWARNING) == IDOK {
                shell_open("ms-settings:privacy-microphone", None);
            }
            false
        }
    }
}

/// grava por cima da aberta, a partir de onde o cursor está
fn substituir() {
    if a().gravacao.is_some() {
        return;
    }
    let de = posicao();
    let Some(x) = &a().aberta else { return };
    if x.formato != Formato::GRAVACAO {
        avisar(&tr("Só dá para substituir um trecho em gravações feitas neste app."));
        return;
    }
    let (arquivo, de) = (x.arquivo.clone(), if de >= x.pcm.len() { x.pcm.len() } else { de });
    a().tocador = None;
    a().corte = None;
    a().ver_texto = false;
    let trabalho = arquivo.with_file_name(TRABALHO);
    let _ = std::fs::remove_file(&trabalho);
    if comecar(trabalho) {
        a().substituindo = Some((arquivo, de));
    }
}

/// fecha a gravação em andamento; devolve o arquivo que ficou e onde o cursor vai
fn terminar_gravacao() -> Option<(PathBuf, usize)> {
    let g = a().gravacao.take()?;
    let gravado = g.terminar();
    let Some((original, de)) = a().substituindo.take() else { return Some((gravado, 0)) };
    let pcm_de = |p: &Path| examinar(p).and_then(|(_, ini, n)| std::fs::read(p).ok()?.get(ini..ini + n).map(<[u8]>::to_vec));
    if let (Some(velho), Some(novo)) = (pcm_de(&original), pcm_de(&gravado)) {
        let junto = efeitos::substituir(&velho, &novo, de);
        let mut dados = wav::cabecalho(Formato::GRAVACAO, junto.len()).to_vec();
        dados.extend_from_slice(&junto);
        if comum::ajustes::gravar_texto_atomico_sem_trava(&original, &dados).is_ok() {
            let _ = std::fs::remove_file(&gravado);
            // a transcrição antiga não vale mais
            let _ = std::fs::remove_file(original.with_extension("txt"));
            return Some((original, de + novo.len()));
        }
    }
    // não deu para juntar: o que foi gravado vira uma gravação separada, sem se perder
    let destino = livre_ao_lado(&gravado, &tr("Nova Gravação"));
    let _ = std::fs::rename(&gravado, &destino);
    Some((destino, 0))
}

fn concluir() {
    let Some(falhou) = a().gravacao.as_ref().map(|g| g.estado.falhou.load(Ordering::SeqCst)) else { return };
    let Some((arquivo, pos)) = terminar_gravacao() else { return };
    listar();
    abrir(&arquivo);
    if let Some(x) = &mut a().aberta {
        x.pos = pos.min(x.pcm.len());
    }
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

fn preparar() {
    let Some(x) = &mut a().aberta else { return };
    if x.faixa.is_some() {
        return;
    }
    let aj = x.ajustes;
    let mut pcm = x.pcm.clone();
    let mut mapa = Vec::new();
    if aj.realce {
        pcm = Arc::new(efeitos::realcar(&pcm, x.formato));
    }
    if aj.silencio {
        let (curto, m) = efeitos::sem_silencios(&pcm, x.formato);
        pcm = Arc::new(curto);
        mapa = m;
    }
    if aj.velocidade != 1.0 {
        pcm = Arc::new(efeitos::na_velocidade(&pcm, x.formato, aj.velocidade));
    }
    x.faixa = Some((pcm, mapa));
}

/// byte do original -> byte da faixa tocada
fn na_faixa(x: &Aberta, byte: usize) -> usize {
    let Some((_, mapa)) = &x.faixa else { return byte };
    let b = if x.ajustes.silencio { efeitos::do_original(mapa, byte) } else { byte };
    let b = (b as f64 / x.ajustes.velocidade as f64) as usize;
    b - b % x.formato.bloco()
}

fn no_original(x: &Aberta, byte: usize) -> usize {
    let Some((_, mapa)) = &x.faixa else { return byte };
    let b = (byte as f64 * x.ajustes.velocidade as f64) as usize;
    let b = if x.ajustes.silencio { efeitos::para_original(mapa, b) } else { b };
    (b - b % x.formato.bloco()).min(x.pcm.len())
}

fn tocar_de(byte: usize) {
    a().tocador = None;
    preparar();
    let Some(x) = &a().aberta else { return };
    let Some((faixa, _)) = &x.faixa else { return };
    let de = na_faixa(x, byte);
    match Tocador::tocar(faixa.clone(), x.formato, de) {
        Some(t) => {
            a().tocador = Some(t);
            ligar_timer();
        }
        None => {
            if de < faixa.len() {
                avisar(&tr("Não foi possível tocar o áudio. Confira a saída de som."));
            }
        }
    }
}

fn posicao() -> usize {
    match (&a().tocador, &a().aberta) {
        (Some(t), Some(x)) => no_original(x, t.posicao()),
        (None, Some(x)) => x.pos,
        _ => 0,
    }
}

/// troca um ajuste de reprodução e continua do mesmo ponto
fn ajustar(f: impl FnOnce(&mut Ajustes)) {
    let pos = posicao();
    let tocando = a().tocador.as_ref().is_some_and(|t| !t.pausado);
    a().tocador = None;
    let Some(x) = &mut a().aberta else { return };
    f(&mut x.ajustes);
    x.faixa = None;
    x.pos = pos;
    biblioteca::guardar_ajustes(&x.arquivo, x.ajustes);
    let arquivo = x.arquivo.clone();
    let favorita = x.ajustes.favorita;
    if let Some(it) = a().itens.iter_mut().find(|i| i.arquivo == arquivo) {
        it.favorita = favorita;
    }
    if tocando {
        tocar_de(pos);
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
    if biblioteca::mover(&x.arquivo, &destino).is_err() {
        avisar(&tr("Não foi possível renomear a gravação."));
        return;
    }
    x.arquivo = destino.clone();
    listar();
    a().sel = a().itens.iter().position(|i| i.arquivo == destino).unwrap_or(0);
}

fn para_lixeira(caminhos: &[PathBuf]) -> bool {
    let mut de: Vec<u16> = Vec::new();
    for c in caminhos {
        de.extend(c.as_os_str().to_string_lossy().encode_utf16());
        de.push(0);
    }
    de.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(de.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 }
}

fn apagar() {
    a().tocador = None;
    let Some(x) = &a().aberta else { return };
    let arquivo = x.arquivo.clone();
    let nome = arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if message_box(&cf!(tr("Apagar \"%ls\"? O arquivo vai para a Lixeira."), nome), &titulo(), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    if !para_lixeira(&biblioteca::todos(&arquivo)) {
        avisar(&tr("Não foi possível apagar a gravação."));
    }
    a().aberta = None;
    listar();
    abrir_primeira();
}

fn duplicar() {
    let Some(x) = &a().aberta else { return };
    let arquivo = x.arquivo.clone();
    let base = arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let novo = livre_ao_lado(&arquivo, &format!("{base} ({})", tr("cópia")));
    if biblioteca::copiar(&arquivo, &novo).is_err() {
        avisar(&tr("Não foi possível salvar o documento."));
        return;
    }
    listar();
    abrir(&novo);
}

/// "" é a raiz (só "Todas as Gravações")
fn mover_para(pasta: &str) {
    a().tocador = None;
    let Some(x) = &a().aberta else { return };
    let de = x.arquivo.clone();
    let para = a().pasta.join(pasta).join(de.file_name().unwrap_or_default());
    if para == de {
        return;
    }
    if para.exists() {
        avisar(&tr("Já existe uma gravação com esse nome."));
        return;
    }
    if biblioteca::mover(&de, &para).is_err() {
        avisar(&tr("Não foi possível mover a gravação."));
        return;
    }
    listar();
    abrir(&para);
}

fn ver(v: Vista) {
    a().vista = v;
    a().scroll = 0.0;
    abrir_primeira();
}

fn campo_pasta(nome: String, r: RectF) {
    field_open(r, &nome.clone(), 13.0, true, move |t, key| {
        let novo = wav::nome_de_arquivo(&t);
        if key == VK_ESCAPE.0 as i32 || novo.is_empty() || novo == nome || novo.starts_with('.') {
            return;
        }
        let destino = a().pasta.join(&novo);
        if destino.exists() && !novo.eq_ignore_ascii_case(&nome) {
            avisar(&tr("Já existe uma pasta com esse nome."));
            return;
        }
        a().tocador = None;
        if std::fs::rename(a().pasta.join(&nome), destino).is_ok() {
            listar();
            ver(Vista::Pasta(novo));
        }
    });
}

fn nova_pasta() {
    let base = tr("Nova Pasta");
    let mut nome = base.clone();
    let mut n = 2;
    while a().pasta.join(&nome).exists() {
        nome = format!("{base} {n}");
        n += 1;
    }
    if std::fs::create_dir_all(a().pasta.join(&nome)).is_ok() {
        ver(Vista::Pasta(nome.clone()));
        campo_pasta(nome, seletor());
    }
}

fn apagar_pasta() {
    let Vista::Pasta(nome) = a().vista.clone() else { return };
    if message_box(&cf!(tr("Apagar a pasta \"%ls\"? As gravações dela vão para a Lixeira."), nome.clone()), &titulo(), MB_OKCANCEL | MB_ICONWARNING) != IDOK {
        return;
    }
    a().tocador = None;
    a().aberta = None;
    if !para_lixeira(&[a().pasta.join(&nome)]) {
        avisar(&tr("Não foi possível apagar a gravação."));
    }
    listar();
    ver(Vista::Todas);
}

/// mostra um menu no ponto do mouse; devolve o item escolhido (0: nenhum)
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

fn menu_vista() {
    let pastas = biblioteca::pastas(&a().pasta);
    let v = a().vista.clone();
    let mut itens = vec![(1, tr("Todas as Gravações"), v == Vista::Todas), (2, tr("Favoritas"), v == Vista::Favoritas), (0, String::new(), false)];
    for (i, p) in pastas.iter().enumerate() {
        itens.push((100 + i, p.clone(), v == Vista::Pasta(p.clone())));
    }
    if !pastas.is_empty() {
        itens.push((0, String::new(), false));
    }
    itens.push((3, tr("Nova Pasta"), false));
    if matches!(v, Vista::Pasta(_)) {
        itens.push((4, tr("Renomear Pasta"), false));
        itens.push((5, tr("Apagar Pasta"), false));
    }
    match menu(&itens) {
        1 => ver(Vista::Todas),
        2 => ver(Vista::Favoritas),
        3 => nova_pasta(),
        4 => {
            if let Vista::Pasta(n) = v {
                campo_pasta(n, seletor());
            }
        }
        5 => apagar_pasta(),
        i if i >= 100 => {
            if let Some(p) = pastas.get(i - 100) {
                ver(Vista::Pasta(p.clone()));
            }
        }
        _ => {}
    }
}

/// o botão direito numa gravação
fn menu_item() {
    let Some(x) = &a().aberta else { return };
    let favorita = x.ajustes.favorita;
    let pastas = biblioteca::pastas(&a().pasta);
    let mut itens = vec![(1, tr("Favorita"), favorita), (2, tr("Duplicar"), false), (3, tr("Exportar…"), false), (0, String::new(), false)];
    itens.push((10, cf!(tr("Mover para %ls"), tr("Todas as Gravações")), false));
    for (i, p) in pastas.iter().enumerate() {
        itens.push((100 + i, cf!(tr("Mover para %ls"), p.clone()), false));
    }
    itens.push((0, String::new(), false));
    itens.push((4, tr("Apagar"), false));
    match menu(&itens) {
        1 => ajustar(|a| a.favorita = !a.favorita),
        2 => duplicar(),
        3 => exportar(),
        4 => apagar(),
        10 => mover_para(""),
        i if i >= 100 => {
            if let Some(p) = pastas.get(i - 100) {
                mover_para(p);
            }
        }
        _ => {}
    }
}

/// velocidade, pular silêncios e realçar: valem só na reprodução, a gravação não muda
fn menu_opcoes() {
    let Some(x) = &a().aberta else { return };
    let aj = x.ajustes;
    let mut itens: Vec<(usize, String, bool)> = VELOCIDADES.iter().enumerate().map(|(i, v)| (10 + i, cf!(tr("Velocidade %ls×"), v.to_string()), aj.velocidade == *v)).collect();
    itens.push((0, String::new(), false));
    itens.push((1, tr("Pular Silêncios"), aj.silencio));
    itens.push((2, tr("Realçar Gravação"), aj.realce));
    match menu(&itens) {
        1 => ajustar(|a| a.silencio = !a.silencio),
        2 => ajustar(|a| a.realce = !a.realce),
        i if i >= 10 => ajustar(|a| a.velocidade = VELOCIDADES[(i - 10).min(VELOCIDADES.len() - 1)]),
        _ => {}
    }
}

/// mostra a transcrição; na primeira vez, pede ao Windows numa linha à parte
fn alternar_transcricao() {
    a().ver_texto = !a().ver_texto;
    a().rolagem_texto = 0.0;
    if !a().ver_texto {
        return;
    }
    let Some(x) = &a().aberta else { return };
    if x.transcricao.is_some() || !a().transcrevendo.insert(x.arquivo.clone()) {
        return;
    }
    let (arquivo, h) = (x.arquivo.clone(), wnd().0 as isize);
    std::thread::spawn(move || {
        let t = transcrever::transcrever(&arquivo);
        let p = Box::into_raw(Box::new((arquivo, t)));
        unsafe {
            if PostMessageW(HWND(h as *mut _), WM_TRANSCRITO, WPARAM(0), LPARAM(p as isize)).is_err() {
                drop(Box::from_raw(p));
            }
        }
    });
}

fn transcrito(arquivo: PathBuf, texto: Option<String>) {
    a().transcrevendo.remove(&arquivo);
    let Some(texto) = texto else {
        a().ver_texto = false;
        avisar(&tr("Não foi possível transcrever. O Windows precisa do reconhecimento de fala instalado."));
        return;
    };
    // a gravação pode ter sido apagada ou renomeada enquanto isso
    if !arquivo.exists() {
        return;
    }
    let _ = std::fs::write(arquivo.with_extension("txt"), &texto);
    if let Some(it) = a().itens.iter_mut().find(|i| i.arquivo == arquivo) {
        it.texto = texto.to_lowercase();
    }
    if let Some(x) = a().aberta.as_mut().filter(|x| x.arquivo == arquivo) {
        x.transcricao = Some(texto);
    }
}

fn seletor() -> RectF {
    rf(12.0, BARRA + 2.0, LADO - 12.0, BARRA + 30.0)
}

fn campo_busca(r: RectF) {
    let q = a().busca.clone();
    field_open(rf(r.left + 28.0, r.top, r.right - 8.0, r.bottom), &q, 13.0, false, |t, key| {
        a().busca = if key == VK_ESCAPE.0 as i32 { String::new() } else { t };
        a().scroll = 0.0;
    });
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
    let destino = livre_ao_lado(&x.arquivo, &format!("{base} ({})", tr("aparada")));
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
    fill(rf(0.0, 0.0, LADO, sz.height), if dark { rgb(36, 36, 38, 1.0) } else { branco }, 0.0);
    fill(rf(LADO - 0.5, 0.0, LADO, sz.height), fio, 0.0);
    let base_lista = sz.height - 84.0;
    // a pasta que está à vista e a busca
    let sr = seletor();
    let vista = match &a().vista {
        Vista::Todas => tr("Todas as Gravações"),
        Vista::Favoritas => tr("Favoritas"),
        Vista::Pasta(p) => p.clone(),
    };
    text(&format!("{vista}  ▾"), &fmt_wa(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER), sr, tinta);
    a().hits.push((Alvo::Vista, sr));
    let br_ = rf(12.0, BARRA + 34.0, LADO - 12.0, BARRA + 62.0);
    fill(br_, fio, 7.0);
    icon_search(pt(br_.left + 15.0, BARRA + 48.0), cinza, 0.8);
    if app2d::s().field.h.0.is_null() {
        let q = a().busca.clone();
        text(&if q.is_empty() { tr("Buscar") } else { q.clone() }, &fmt(12.5), rf(br_.left + 28.0, br_.top, br_.right - 8.0, br_.bottom), if q.is_empty() { cinza } else { tinta });
    }
    a().hits.push((Alvo::Busca, br_));
    push_clip(rf(0.0, TOPO_LISTA, LADO, base_lista));
    let nome_f = fmt_w(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD);
    let sub_f = fmt(11.5);
    let dir_f = fmt_wa(11.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING);
    let gravando = a().gravacao.as_ref().map(|g| g.arquivo.clone());
    let mut y = TOPO_LISTA + 2.0 - a().scroll;
    let lista = visiveis();
    for &i in &lista {
        let it = &a().itens[i];
        if Some(&it.arquivo) == gravando.as_ref() {
            continue;
        }
        if y + LINHA > TOPO_LISTA && y < base_lista {
            let r = rf(0.0, y, LADO - 0.5, y + LINHA);
            let sel = a().gravacao.is_none() && a().aberta.as_ref().is_some_and(|x| x.arquivo == it.arquivo);
            if sel {
                fill(r, kit::destaque(), 0.0);
            } else {
                fill(rf(14.0, r.bottom - 0.5, LADO, r.bottom), fio, 0.0);
            }
            let (t1, t2) = if sel { (branco, rgb(255, 255, 255, 0.8)) } else { (tinta, cinza) };
            let estrela = if it.favorita { "★ " } else { "" };
            text(&format!("{estrela}{}", it.nome), &nome_f, rf(r.left + 14.0, y + 6.0, r.right - 8.0, y + 26.0), t1);
            text(&quando(it.quando), &sub_f, rf(r.left + 14.0, y + 27.0, r.right - 60.0, y + 45.0), t2);
            text(&duracao(it.segundos), &dir_f, rf(r.right - 60.0, y + 27.0, r.right - 14.0, y + 45.0), t2);
            a().hits.push((Alvo::Item(i), rf(r.left, r.top.max(TOPO_LISTA), r.right, r.bottom.min(base_lista))));
        }
        y += LINHA;
    }
    pop_clip();
    if lista.is_empty() && a().gravacao.is_none() {
        text(&tr("Nenhuma gravação"), &centro, rf(0.0, TOPO_LISTA, LADO, base_lista), cinza);
    }
    fill(rf(0.0, base_lista, LADO - 0.5, sz.height), if dark { rgb(44, 44, 46, 1.0) } else { rgb(242, 242, 242, 1.0) }, 0.0);
    fill(rf(0.0, base_lista, LADO, base_lista + 0.5), fio, 0.0);
    let cg = pt(LADO / 2.0, sz.height - 42.0);
    circle(cg, 22.0, cinza, false, 2.0);
    if a().gravacao.is_some() {
        fill(rf(cg.x - 9.0, cg.y - 9.0, cg.x + 9.0, cg.y + 9.0), vermelho, 4.0);
    } else {
        circle(cg, 18.0, vermelho, true, 0.0);
    }
    a().hits.push((if a().gravacao.is_some() { Alvo::Concluir } else { Alvo::Gravar }, rf(cg.x - 25.0, cg.y - 25.0, cg.x + 25.0, cg.y + 25.0)));

    // lado direito
    let (x0, x1) = (LADO + 28.0, sz.width - 28.0);
    let meio = (LADO + sz.width) / 2.0;
    // a onda grande vai de ponta a ponta; embaixo dela vêm a régua, a onda inteira, o relógio e os controles
    let onda = rf(LADO, BARRA, sz.width, (sz.height - 232.0).max(BARRA + 110.0));
    a().onda = onda;
    let cy = (onda.top + onda.bottom) / 2.0;
    let alt = (onda.bottom - onda.top) / 2.0 - 16.0;
    let fundo = if dark { rgb(44, 44, 46, 1.0) } else { rgb(244, 244, 245, 1.0) };
    let titulo_f = fmt_wa(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let relogio = fmt_wa(30.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER);
    let pequeno = fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER);
    // o nome fica no meio da barra de cima, entre a lista e os botões
    let nr = rf(LADO + 8.0, 10.0, (sz.width - 260.0).max(LADO + 90.0), 42.0);
    let rr = rf(LADO, onda.bottom + 30.0, sz.width, onda.bottom + 74.0);
    let tempo_r = rf(x0, sz.height - 132.0, x1, sz.height - 88.0);
    let yb = sz.height - 44.0;
    let pps = (onda.right - onda.left) as f64 / JANELA;
    // a régua: um risco e o tempo a cada segundo, sob o ponto certo da onda grande
    let regua = |agora: f64| {
        let mut seg = (agora - JANELA / 2.0).max(0.0).floor();
        while seg <= agora + JANELA / 2.0 + 1.0 {
            let x = meio + ((seg - agora) * pps) as f32;
            if x >= onda.left && x <= onda.right {
                line(pt(x, onda.bottom), pt(x, onda.bottom + 7.0), fio, 1.0);
                let t = seg as u64;
                text(&format!("{:02}:{:02}", t / 60, t % 60), &pequeno, rf(x - 28.0, onda.bottom + 8.0, x + 28.0, onda.bottom + 24.0), cinza);
            }
            seg += 1.0;
        }
    };
    let cursor = |x: f32, cor: Cor| {
        line(pt(x, onda.top + 8.0), pt(x, onda.bottom - 4.0), cor, 1.5);
        circle(pt(x, onda.top + 8.0), 3.5, cor, true, 0.0);
        circle(pt(x, onda.bottom - 4.0), 3.5, cor, true, 0.0);
    };
    let botao = |x: f32, raio: f32, ic: &str, alvo: Alvo, cor: Cor, cheio: bool| {
        let r = rf(x - raio, yb - raio, x + raio, yb + raio);
        if cheio {
            circle(pt(x, yb), raio, fio, true, 0.0);
        }
        text(ic, &icones, r, cor);
        a().hits.push((alvo, r));
    };

    if let Some(g) = &a().gravacao {
        let pausada = g.estado.pausada.load(Ordering::SeqCst);
        let de_quem = a().substituindo.as_ref().map(|s| s.0.clone()).unwrap_or_else(|| g.arquivo.clone());
        text(&de_quem.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), &titulo_f, nr, tinta);
        fill(onda, fundo, 0.0);
        text(&if pausada { tr("Em pausa") } else { tr("Gravando…") }, &centro, rf(x0, onda.bottom + 34.0, x1, onda.bottom + 54.0), if pausada { cinza } else { vermelho });
        let picos = g.estado.picos.lock().unwrap_or_else(|e| e.into_inner());
        // as mais novas na borda direita do meio, como o Gravador do Mac
        let passo = 4.0;
        let n = (((onda.right - onda.left) / 2.0) / passo).max(0.0) as usize;
        for (k, p) in picos.iter().rev().take(n * 2).enumerate() {
            let x = meio - k as f32 * passo;
            if x < onda.left {
                break;
            }
            let h_ = (p.sqrt() * alt).max(1.0);
            line(pt(x, cy - h_), pt(x, cy + h_), vermelho, 2.0);
        }
        drop(picos);
        cursor(meio + 3.0, vermelho);
        text(&duracao(g.segundos()), &relogio, tempo_r, tinta);
        botao(meio - 40.0, 22.0, if pausada { "\u{E7C8}" } else { "\u{E769}" }, Alvo::PausarGravacao, if pausada { vermelho } else { tinta }, false);
        let feito = tr("Concluir");
        let larg = text_w(&centro, &feito) + 36.0;
        let r = rf(meio - 6.0, yb - 18.0, meio - 6.0 + larg, yb + 18.0);
        fill(r, kit::destaque(), 18.0);
        text(&feito, &centro, r, branco);
        a().hits.push((Alvo::Concluir, r));
    } else if let Some(x) = &a().aberta {
        let nome = x.arquivo.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if app2d::s().field.h.0.is_null() {
            text(&nome, &titulo_f, nr, tinta);
        }
        // só o texto do nome é clicável: o resto da barra continua arrastando a janela
        let meia = (text_w(&titulo_f, &nome) / 2.0 + 6.0).min((nr.right - nr.left) / 2.0);
        let no_nome = rf((nr.left + nr.right) / 2.0 - meia, nr.top, (nr.left + nr.right) / 2.0 + meia, nr.bottom);
        a().hits.push((Alvo::Nome, no_nome));
        bar_button(no_nome);
        fill(onda, fundo, 0.0);
        if a().ver_texto {
            let t = match &x.transcricao {
                Some(t) if t.is_empty() => tr("Nenhuma fala reconhecida."),
                Some(t) => t.clone(),
                None => tr("Transcrevendo…"),
            };
            let f = fmt_full(14.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING, true, None);
            unsafe {
                let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
            }
            let dentro = rf(onda.left + 14.0, onda.top + 12.0, onda.right - 14.0, onda.bottom - 12.0);
            push_clip(dentro);
            text(&t, &f, rf(dentro.left, dentro.top - a().rolagem_texto, dentro.right, dentro.top - a().rolagem_texto + 20000.0), tinta);
            pop_clip();
        }
        let total = x.pcm.len().max(1);
        let pos = posicao();
        let frac = pos as f32 / total as f32;
        let barras_de = |r: RectF, ate_frac: f32| {
            // a onda inteira dentro de `r`, até o cursor na cor de destaque
            let (e, d) = (r.left + 6.0, r.right - 6.0);
            let barras = (((d - e) / 3.0) as usize).max(1);
            let n = x.picos.len();
            if n == 0 {
                return;
            }
            let largura = barras.min(n);
            let (meio_y, h_max) = ((r.top + r.bottom) / 2.0, (r.bottom - r.top) / 2.0 - 4.0);
            for k in 0..largura {
                let (i0, i1) = (k * n / largura, ((k + 1) * n / largura).max(k * n / largura + 1));
                let p = x.picos[i0..i1.min(n)].iter().cloned().fold(0.0f32, f32::max);
                let f = (k as f32 + 0.5) / largura as f32;
                let px = e + f * (d - e);
                let h_ = (p.sqrt() * h_max).max(0.5);
                let fora = a().corte.is_some_and(|(de, ate)| f < de || f > ate);
                let cor = if fora { rgb(150, 150, 150, 0.35) } else if f <= ate_frac { kit::destaque() } else { tinta };
                line(pt(px, meio_y - h_), pt(px, meio_y + h_), cor, 1.2);
            }
        };
        if let Some((de, ate)) = a().corte {
            // aparando: a onda grande mostra a gravação inteira, com as duas alças
            if !a().ver_texto {
                barras_de(rf(onda.left, onda.top + 8.0, onda.right, onda.bottom - 8.0), 0.0);
                let (e, d) = (onda.left + 6.0, onda.right - 6.0);
                let amarelo = rgb(255, 204, 0, 1.0);
                for f in [de, ate] {
                    let px = e + f * (d - e);
                    fill(rf(px - 3.0, onda.top, px + 3.0, onda.bottom), amarelo, 3.0);
                }
                cursor(e + frac * (d - e), kit::destaque());
                a().hits.push((Alvo::Onda, onda));
            }
        } else {
            if !a().ver_texto {
                // a onda corre sob o cursor, parado no meio; cada barra é um pedaço fixo do tempo
                let agora = x.formato.segundos(pos);
                let dt = 3.5 / pps;
                let dura = x.formato.segundos(x.pcm.len());
                let mut k = ((agora - JANELA / 2.0).max(0.0) / dt).floor() as u64;
                while (k as f64) * dt < dura && (k as f64) * dt <= agora + JANELA / 2.0 {
                    let t = k as f64 * dt;
                    let (b0, b1) = (x.formato.byte(t).min(x.pcm.len()), x.formato.byte(t + dt).min(x.pcm.len()));
                    let px = meio + ((t - agora) * pps) as f32;
                    k += 1;
                    if px < onda.left || px > onda.right || b1 <= b0 {
                        continue;
                    }
                    let h_ = (wav::pico(&x.pcm[b0..b1]).sqrt() * alt).max(0.5);
                    line(pt(px, cy - h_), pt(px, cy + h_), tinta, 1.2);
                }
                regua(agora);
                cursor(meio, kit::destaque());
                a().hits.push((Alvo::Rolo, onda));
            }
            // a gravação inteira em miniatura: clicar ou arrastar leva o cursor para lá
            fill(rf(x0, rr.top, x1, rr.bottom), fundo, 6.0);
            let inteira = rf(x0, rr.top, x1, rr.bottom);
            barras_de(inteira, -1.0);
            let cx = x0 + 6.0 + frac * (x1 - x0 - 12.0);
            line(pt(cx, rr.top - 2.0), pt(cx, rr.bottom + 2.0), kit::destaque(), 2.5);
            a().onda = inteira;
            a().hits.push((Alvo::Onda, inteira));
            text("00:00", &fmt(10.5), rf(x0, rr.bottom + 2.0, x0 + 60.0, rr.bottom + 18.0), cinza);
            let fim_t = x.formato.segundos(x.pcm.len()) as u64;
            text(&format!("{:02}:{:02}", fim_t / 60, fim_t % 60), &fmt_wa(10.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING), rf(x1 - 60.0, rr.bottom + 2.0, x1, rr.bottom + 18.0), cinza);
        }
        let cs = (x.formato.segundos(pos) * 100.0) as u64;
        let t = if cs >= 360_000 {
            format!("{}:{:02}:{:02}.{:02}", cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100)
        } else {
            format!("{:02}:{:02}.{:02}", cs / 6000, cs / 100 % 60, cs % 100)
        };
        text(&t, &relogio, tempo_r, tinta);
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
            botao(meio - 72.0, 20.0, "", Alvo::Voltar15, tinta, false);
            // tocar e pausar são só o desenho, grande, sem círculo
            let r = rf(meio - 24.0, yb - 24.0, meio + 24.0, yb + 24.0);
            text(if tocando { "\u{E769}" } else { "\u{E768}" }, &fmt_full(27.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER, false, Some(&icon_family())), r, tinta);
            a().hits.push((Alvo::Tocar, r));
            botao(meio + 72.0, 20.0, "", Alvo::Avancar15, tinta, false);
            seta_15(pt(meio - 72.0, yb), false, tinta);
            seta_15(pt(meio + 72.0, yb), true, tinta);
            // substituir a partir do cursor
            let rotulo = tr("Substituir");
            let larg = text_w(&centro, &rotulo) + 24.0;
            let r = rf((x1 - larg).max(meio + 100.0), yb - 16.0, (x1 - larg).max(meio + 100.0) + larg, yb + 16.0);
            fill(r, fio, 16.0);
            text(&rotulo, &centro, r, vermelho);
            a().hits.push((Alvo::Substituir, r));
        }
        // barra de cima: aparar, exportar, apagar
        let favorita = x.ajustes.favorita;
        let estrela = if favorita { "\u{E735}" } else { "\u{E734}" };
        let botoes = [("\u{E74D}", Alvo::Apagar), ("\u{EDE1}", Alvo::Exportar), ("\u{E8C6}", Alvo::Aparar), ("\u{E9E9}", Alvo::Opcoes), (estrela, Alvo::Favorita), ("\u{E8BD}", Alvo::Transcricao)];
        for (i, (ic, alvo)) in botoes.into_iter().enumerate() {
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

/// a seta circular com "15" no meio
fn seta_15(c: D2D_POINT_2F, horario: bool, cor: Cor) {
    let r = 11.5;
    let lado = if horario { 1.0 } else { -1.0 };
    // o arco começa no alto e dá quase a volta toda; a ponta fica no alto
    let ponto = |g: f32| pt(c.x + lado * r * g.sin(), c.y - r * g.cos());
    let mut g = 0.75f32;
    while g < std::f32::consts::TAU - 0.05 {
        line(ponto(g), ponto((g + 0.25).min(std::f32::consts::TAU)), cor, 1.5);
        g += 0.25;
    }
    let topo = ponto(0.0);
    line(topo, pt(topo.x - lado * 4.5, topo.y - 3.5), cor, 1.5);
    line(topo, pt(topo.x - lado * 4.5, topo.y + 3.5), cor, 1.5);
    text("15", &fmt_wa(8.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER), rf(c.x - 10.0, c.y - 7.0, c.x + 10.0, c.y + 8.0), cor);
}

/// a fração (0..1) da onda na posição x
fn fracao(x: f32) -> f32 {
    let r = a().onda;
    ((x - r.left - 6.0) / (r.right - r.left - 12.0).max(1.0)).clamp(0.0, 1.0)
}

fn arrastar(x: f32) {
    let f = fracao(x);
    match a().arrasto {
        Arrasto::Rolar(x_ini, byte) => {
            let Some(x_) = &a().aberta else { return };
            let dura = x_.formato.segundos(x_.pcm.len());
            let pps = ((size().width - LADO) as f64 / JANELA).max(1.0);
            let alvo = x_.formato.byte((x_.formato.segundos(byte) - (x - x_ini) as f64 / pps).min(dura)).min(x_.pcm.len());
            ir_para(alvo);
        }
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
            let meio_r = (r.left + r.right) / 2.0;
            let r = rf(meio_r - 110.0, r.top + 4.0, meio_r + 110.0, r.bottom - 4.0);
            field_open(r, &nome, 14.0, true, |t, key| {
                if key != VK_ESCAPE.0 as i32 {
                    renomear(&t);
                }
            });
        }
        Alvo::Rolo => {
            a().arrasto = Arrasto::Rolar(x, posicao());
            unsafe {
                SetCapture(wnd());
            }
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
        Alvo::Vista => {
            if a().gravacao.is_none() {
                menu_vista();
            }
        }
        Alvo::Busca => campo_busca(r),
        Alvo::Substituir => substituir(),
        Alvo::Opcoes => menu_opcoes(),
        Alvo::Favorita => ajustar(|a| a.favorita = !a.favorita),
        Alvo::Transcricao => alternar_transcricao(),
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
                            let p = posicao();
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
            WM_TRANSCRITO => {
                let (arquivo, texto) = *Box::from_raw(l.0 as *mut (PathBuf, Option<String>));
                transcrito(arquivo, texto);
                invalidate();
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                if let Some((Alvo::Item(i), _)) = a().hits.iter().rev().find(|(_, r)| in_rect(r, x, y)).copied() {
                    if a().gravacao.is_none() {
                        if let Some(p) = a().itens.get(i).map(|x| x.arquivo.clone()) {
                            abrir(&p);
                            invalidate();
                            menu_item();
                        }
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            WM_MOUSEWHEEL => {
                let mut p = POINT { x: get_x_lparam(l), y: get_y_lparam(l) };
                let _ = ScreenToClient(h, &mut p);
                if (p.x as f32 / sc()) > LADO {
                    a().rolagem_texto = (a().rolagem_texto - wheel_delta(w_) / 120.0 * 40.0).max(0.0);
                } else {
                    let mx = (visiveis().len() as f32 * LINHA + 8.0 - (size().height - 84.0 - TOPO_LISTA)).max(0.0);
                    a().scroll = (a().scroll - wheel_delta(w_) / 120.0 * LINHA).clamp(0.0, mx);
                }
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
                } else if ctrl && k == 'D' as u16 && a().gravacao.is_none() {
                    duplicar();
                } else if ctrl && k == 'F' as u16 {
                    if let Some((_, r)) = a().hits.iter().find(|(al, _)| matches!(al, Alvo::Busca)).copied() {
                        campo_busca(r);
                    }
                } else if ctrl && k == 'C' as u16 {
                    if let Some(t) = a().aberta.as_ref().and_then(|x| x.transcricao.clone()).filter(|_| a().ver_texto) {
                        comum::util::clipboard_set_text(h, &t);
                    }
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
                } else if (k == VK_UP.0 || k == VK_DOWN.0) && a().gravacao.is_none() {
                    let lista = visiveis();
                    if !lista.is_empty() {
                        let atual = lista.iter().position(|&i| i == a().sel).unwrap_or(0) as i32;
                        let i = lista[(atual + if k == VK_UP.0 { -1 } else { 1 }).clamp(0, lista.len() as i32 - 1) as usize];
                        let p = a().itens[i].arquivo.clone();
                        abrir(&p);
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            // fechar no meio de uma gravação guarda o que foi gravado
            WM_CLOSE => {
                terminar_gravacao();
                a().tocador = None;
                return DefWindowProcW(h, m, w_, l);
            }
            WM_QUERYENDSESSION => {
                terminar_gravacao();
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
        vista: Vista::Todas,
        busca: String::new(),
        substituindo: None,
        transcrevendo: Default::default(),
        ver_texto: false,
        rolagem_texto: 0.0,
    });
    // uma substituição interrompida por uma queda vira uma gravação normal
    for dir in std::iter::once(String::new()).chain(biblioteca::pastas(&a().pasta)) {
        let sobra = a().pasta.join(dir).join(TRABALHO);
        if sobra.exists() {
            // o nome tem de estar livre nesta pasta: o rename passaria por cima de uma gravação
            let _ = std::fs::rename(&sobra, livre_ao_lado(&sobra, &tr("Nova Gravação")));
        }
    }
    listar();
    abrir_primeira();
    set_bar_wanted(BARRA);
    set_bar_sempre(); // o Gravador do Mac tem a barra unificada também no Sequoia
    let Some(h) = create_main("WacOSVoiceMemosJanela", &titulo(), proc_, 860, 560) else { std::process::exit(1) };
    show(h, SW_SHOWNORMAL);
    std::process::exit(run());
}
