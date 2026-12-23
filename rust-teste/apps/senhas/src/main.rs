//! Senhas: o app Senhas do macOS sobre o cofre do Safari (crate `cofre`): o que o Safari guarda aparece aqui e o que
//! se muda aqui o Safari passa a preencher.
//!
//! - Abre trancado: Windows Hello (rosto, digital ou PIN) ou a senha da conta do Windows. Tranca de novo ao minimizar,
//!   ao bloquear o PC, com 5 minutos parado ou com Ctrl+L; trancado, nenhuma senha fica na memória do app.
//! - Copiar uma senha a deixa fora do histórico da área de transferência e a apaga depois de 60 segundos.
//! - Todas, Segurança (fracas, repetidas e de páginas sem https), busca, nova senha (com senha forte gerada), editar,
//!   excluir e importar CSV (Chrome, Edge, Firefox, Senhas da Apple).
//! - --foto <png>: dados de exemplo, nunca os do usuário. --trancado: a foto da tela de bloqueio.
#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::sync::Mutex;

use cofre::Senha;
use comum::app2d::{self, *};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Gdi::{UpdateWindow, HDC};
use comum::windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use comum::windows::Win32::System::SystemInformation::GetTickCount;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;

const CLASSE: &str = "WacOSPasswordsJanela";
const WM_FIELDLOST: u32 = WM_APP + 77;
/// a resposta do Windows Hello está em `HELLO` (a mensagem sozinha não destranca nada)
const WM_HELLO: u32 = WM_APP + 80;
const WM_PROXIMO: u32 = WM_APP + 81;
const WM_OUTRA_VEZ: u32 = WM_APP + 82;
const WM_WTSSESSION: u32 = 0x02B1;
const WTS_LOCK: usize = 0x7;
const T_OCIOSO: usize = 1;
const T_AREA: usize = 2;
const OCIOSO_MS: u32 = 5 * 60 * 1000;

const BARRA: f32 = 52.0;
const LATERAL: f32 = 200.0;
const LISTA: f32 = 300.0;
const LINHA: f32 = 52.0;

static HELLO: Mutex<Option<Option<bool>>> = Mutex::new(None);

struct Item {
    perfil: String,
    pasta: PathBuf,
    s: Senha,
}

#[derive(PartialEq, Clone, Copy, Default)]
enum Estado {
    #[default]
    Trancado,
    /// o Windows Hello está na tela
    Esperando,
    /// sem o Hello: a senha da conta do Windows num campo
    PedeConta,
    Aberto,
}

/// o formulário de senha nova ou editada
#[derive(Default, Clone)]
struct Form {
    /// a entrada editada (pasta, id); None = nova
    de: Option<(PathBuf, String)>,
    campos: [String; 3],
    mostrar: bool,
    erro: String,
}
const C_SITE: usize = 0;
const C_USUARIO: usize = 1;
const C_SENHA: usize = 2;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Acao {
    Destrancar,
    CampoConta,
    Todas,
    Seguranca,
    Busca,
    Nova,
    Importar,
    Trancar,
    Linha(usize),
    CopiarUsuario,
    CopiarSenha,
    Mostrar,
    Abrir,
    Editar,
    Excluir,
    Campo(usize),
    Gerar,
    MostrarForm,
    Salvar,
    Cancelar,
}

/// o que o EDIT aberto está editando
#[derive(Clone, Copy, PartialEq, Default)]
enum Editando {
    #[default]
    Nada,
    Busca,
    Campo(usize),
    Conta,
}

#[derive(Default)]
struct Tf {
    titulo: Option<IDWriteTextFormat>,
    grande: Option<IDWriteTextFormat>,
    corpo: Option<IDWriteTextFormat>,
    forte: Option<IDWriteTextFormat>,
    meio: Option<IDWriteTextFormat>,
    pequeno: Option<IDWriteTextFormat>,
    rotulo: Option<IDWriteTextFormat>,
    inicial: Option<IDWriteTextFormat>,
    inicial_grande: Option<IDWriteTextFormat>,
    mono: Option<IDWriteTextFormat>,
    texto: Option<IDWriteTextFormat>,
}

#[derive(Default)]
struct App {
    estado: Estado,
    itens: Vec<Item>,
    /// há um cofre que não abriu (outra conta, arquivo estragado)
    ilegivel: bool,
    seguranca: bool,
    busca: String,
    /// (pasta, id) da entrada escolhida
    sel: Option<(PathBuf, String)>,
    mostrar: bool,
    form: Option<Form>,
    editando: Editando,
    conta_errada: bool,
    rolagem: f32,
    hits: Vec<(Acao, RectF)>,
    ultimo_uso: u32,
    /// sequência da área de transferência com uma senha copiada
    copiada: Option<u32>,
    aviso: String,
    tf: Tf,
}
static A: Global<Option<App>> = Global::new(None);
fn a() -> &'static mut App {
    A.get().as_mut().unwrap()
}
macro_rules! tf {
    ($n:ident) => {
        a().tf.$n.as_ref().unwrap()
    };
}

fn agora_ms() -> u32 {
    unsafe { GetTickCount() }
}
fn titulo_app() -> String {
    tr("Senhas")
}

// ------------------------------------------------------------------ os dados
fn carregar() {
    // um diálogo aberto deixa o app trancar no meio de uma ação: trancado, as senhas não voltam para a memória
    if app2d::modo_foto() || a().estado != Estado::Aberto {
        return;
    }
    let mut itens = Vec::new();
    let mut ilegivel = false;
    for (perfil, pasta) in cofre::perfis() {
        match cofre::ler(&pasta) {
            Ok(v) => itens.extend(v.into_iter().map(|s| Item { perfil: perfil.clone(), pasta: pasta.clone(), s })),
            Err(_) => ilegivel = true,
        }
    }
    itens.sort_by_key(|i| (nome_do_site(&i.s.site).to_lowercase(), i.s.usuario.to_lowercase()));
    a().itens = itens;
    a().ilegivel = ilegivel;
}

fn exemplo() {
    let dados = [
        ("apple.com", "alex@example.com", "tmq7pk-Rvnbxa-hcsdwe", 1_797_000_000),
        ("github.com", "alex", "kf7mhq-vrtbzp-Ydcauw", 1_790_000_000),
        ("example.org", "alex@example.com", "senha123", 1_760_000_000),
        ("forum.example.net", "alex", "Verde-Limao-2024!", 1_750_000_000),
        ("loja.example.com", "alex@example.com", "Verde-Limao-2024!", 1_751_000_000),
        ("http://router.local", "admin", "h4Gd-99xQ-pLm2", 1_730_000_000),
    ];
    a().itens = dados.iter().enumerate().map(|(k, (site, u, s, m))| Item { perfil: String::new(), pasta: PathBuf::new(), s: Senha { id: k.to_string(), site: (*site).into(), usuario: (*u).into(), senha: (*s).into(), mudado: *m } }).collect();
    a().itens.sort_by_key(|i| nome_do_site(&i.s.site).to_lowercase());
}

/// "http://router.local" -> "router.local" para a lista
fn nome_do_site(site: &str) -> &str {
    site.split_once("://").map_or(site, |x| x.1)
}

fn avisos(i: &Item) -> Vec<String> {
    let mut v = Vec::new();
    let repetida = a().itens.iter().filter(|x| x.s.senha == i.s.senha && x.s.site != i.s.site).count();
    if repetida > 0 {
        v.push(tr("Senha usada também em outros sites."));
    }
    if cofre::fraca(&i.s.senha) {
        v.push(tr("Senha fraca: curta, só números ou muito comum."));
    }
    if i.s.site.starts_with("http://") {
        v.push(tr("Este site não usa uma conexão segura (https)."));
    }
    v
}

fn visiveis() -> Vec<usize> {
    let q = a().busca.to_lowercase();
    a().itens
        .iter()
        .enumerate()
        .filter(|(_, i)| q.is_empty() || i.s.site.to_lowercase().contains(&q) || i.s.usuario.to_lowercase().contains(&q))
        .filter(|(_, i)| !a().seguranca || !avisos(i).is_empty())
        .map(|(k, _)| k)
        .collect()
}
fn escolhida() -> Option<usize> {
    let (pasta, id) = a().sel.as_ref()?;
    a().itens.iter().position(|i| i.pasta == *pasta && i.s.id == *id)
}
fn escolher(k: usize) {
    let i = &a().itens[k];
    a().sel = Some((i.pasta.clone(), i.s.id.clone()));
    a().mostrar = false;
}

// ------------------------------------------------------------------ trancar e destrancar
fn trancar() {
    if a().estado == Estado::Aberto || a().estado == Estado::PedeConta {
        fechar_campo();
        a().itens.clear();
        a().sel = None;
        a().form = None;
        a().busca.clear();
        a().mostrar = false;
        a().aviso.clear();
        a().conta_errada = false;
        a().rolagem = 0.0;
        a().estado = Estado::Trancado;
        invalidate();
    }
}
fn destrancar() {
    if a().estado == Estado::Esperando {
        return;
    }
    a().estado = Estado::Esperando;
    a().conta_errada = false;
    let h = wnd().0 as isize;
    let mensagem = tr("O Senhas quer mostrar as senhas salvas.");
    std::thread::spawn(move || {
        let r = cofre::pedir_hello(h, &mensagem);
        *HELLO.lock().unwrap() = Some(r);
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_HELLO, WPARAM(0), LPARAM(0));
        }
    });
    invalidate();
}
fn aberto() {
    a().estado = Estado::Aberto;
    a().ultimo_uso = agora_ms();
    carregar();
    if let Some(&k) = visiveis().first() {
        escolher(k);
    }
    invalidate();
}

// ------------------------------------------------------------------ o campo de texto
fn fechar_campo() {
    if !app2d::s().field.h.0.is_null() {
        field_close();
    }
    a().editando = Editando::Nada;
}
fn bolinhas() {
    let h = app2d::s().field.h;
    if !h.0.is_null() {
        unsafe {
            let _ = SendMessageW(h, 0x00CC /* EM_SETPASSWORDCHAR */, WPARAM(0x25CF), LPARAM(0));
        }
    }
}
fn rect_de(acao: Acao) -> Option<RectF> {
    a().hits.iter().find(|h| h.0 == acao).map(|h| h.1)
}
fn abrir_busca() {
    let Some(r) = rect_de(Acao::Busca) else { return };
    let q = a().busca.clone();
    field_open(rf(r.left + 28.0, r.top, r.right - 8.0, r.bottom), &q, 13.0, false, |t, tecla| {
        a().busca = if tecla == VK_ESCAPE.0 as i32 { String::new() } else { t };
        a().editando = Editando::Nada;
    });
    a().editando = Editando::Busca;
}
fn abrir_campo(c: usize) {
    fechar_campo();
    paint();
    let (Some(f), Some(r)) = (a().form.clone(), rect_de(Acao::Campo(c))) else { return };
    field_open(rf(r.left + 8.0, r.top, r.right - 8.0, r.bottom), &f.campos[c], 14.0, false, move |t, tecla| {
        a().editando = Editando::Nada;
        if tecla == VK_ESCAPE.0 as i32 {
            return;
        }
        if let Some(f) = &mut a().form {
            f.campos[c] = t;
            f.erro.clear();
        }
        if tecla == VK_TAB.0 as i32 {
            post(wnd(), WM_PROXIMO, (c + 1) % 3, 0);
        } else if tecla == VK_RETURN.0 as i32 {
            post(wnd(), WM_PROXIMO, 3, 0);
        }
    });
    a().editando = Editando::Campo(c);
    if c == C_SENHA && !f.mostrar {
        bolinhas();
    }
}
fn abrir_conta() {
    let Some(r) = rect_de(Acao::CampoConta) else { return };
    field_open(rf(r.left + 8.0, r.top, r.right - 8.0, r.bottom), "", 14.0, false, |t, tecla| {
        a().editando = Editando::Nada;
        if tecla == VK_RETURN.0 as i32 {
            conferir_conta(&t);
        }
    });
    a().editando = Editando::Conta;
    bolinhas();
}
fn conferir_conta(senha: &str) {
    if a().estado != Estado::PedeConta {
        return;
    }
    if cofre::confere_senha_da_conta(senha) {
        aberto();
    } else {
        a().conta_errada = true;
        // o campo volta, vazio, para tentar de novo
        post(wnd(), WM_OUTRA_VEZ, 0, 0);
        invalidate();
    }
}

// ------------------------------------------------------------------ as ações
fn nova() {
    fechar_campo();
    a().form = Some(Form::default());
    abrir_campo(C_SITE);
}
fn editar() {
    let Some(k) = escolhida() else { return };
    let i = &a().itens[k];
    a().form = Some(Form { de: Some((i.pasta.clone(), i.s.id.clone())), campos: [i.s.site.clone(), i.s.usuario.clone(), i.s.senha.clone()], mostrar: false, erro: String::new() });
}
fn gerar() {
    let Some(s) = cofre::gerar_senha() else { return };
    if let Some(f) = &mut a().form {
        f.campos[C_SENHA] = s;
        f.mostrar = true;
        f.erro.clear();
    }
}
fn salvar() {
    fechar_campo();
    let Some(f) = a().form.clone() else { return };
    let erro = |m: String| {
        if let Some(f) = &mut a().form {
            f.erro = m;
        }
    };
    let Some(site) = cofre::site_digitado(&f.campos[C_SITE]) else { return erro(tr("Digite o endereço do site, como exemplo.com.")) };
    let usuario = f.campos[C_USUARIO].trim().to_string();
    let senha = f.campos[C_SENHA].clone();
    if senha.is_empty() {
        return erro(tr("Digite uma senha."));
    }
    let (pasta, id) = match &f.de {
        Some((p, id)) => (p.clone(), Some(id.clone())),
        None => (cofre::pasta_safari(), None),
    };
    // o mesmo site e usuário já guardado em outra entrada
    let repetida = a().itens.iter().any(|i| i.pasta == pasta && i.s.site == site && i.s.usuario == usuario && Some(&i.s.id) != id.as_ref());
    if repetida && message_box(&tr("Já existe uma senha deste usuário para este site. Substituir?"), &titulo_app(), MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return;
    }
    let mut ficou = String::new();
    let mut removidas = Vec::new();
    let r = cofre::alterar(&pasta, |v| {
        if let Some(id) = &id {
            // a editada toma o lugar da outra do mesmo site e usuário
            removidas = v.iter().filter(|x| x.site == site && x.usuario == usuario && x.id != *id).map(|x| x.id.clone()).collect();
            v.retain(|x| !removidas.contains(&x.id));
        }
        match id.as_ref().and_then(|id| v.iter_mut().find(|x| x.id == *id)) {
            Some(x) => {
                if x.site != site || x.usuario != usuario || x.senha != senha {
                    x.site = site.clone();
                    x.usuario = usuario.clone();
                    x.senha = senha.clone();
                    x.mudado = cofre::agora();
                }
            }
            None => cofre::guardar_em(v, &site, &usuario, &senha),
        }
        ficou = v.iter().find(|x| x.site == site && x.usuario == usuario).map(|x| x.id.clone()).unwrap_or_default();
    });
    if r.is_err() {
        return erro(tr("Não foi possível salvar. Tente de novo."));
    }
    for r in &removidas {
        cofre::anotar_apagada(&pasta, r);
    }
    a().form = None;
    a().seguranca = false;
    a().busca.clear();
    carregar();
    a().sel = Some((pasta, ficou));
    a().mostrar = false;
}
fn excluir() {
    let Some(k) = escolhida() else { return };
    let (pasta, id, quem) = {
        let i = &a().itens[k];
        (i.pasta.clone(), i.s.id.clone(), if i.s.usuario.is_empty() { nome_do_site(&i.s.site).to_string() } else { format!("{} — {}", i.s.usuario, nome_do_site(&i.s.site)) })
    };
    let q = format!("{}\n\n{quem}", tr("Excluir esta senha? O Safari deixa de preenchê-la."));
    if message_box(&q, &titulo_app(), MB_OKCANCEL | MB_ICONWARNING | MB_DEFBUTTON2) != IDOK {
        return;
    }
    if cofre::alterar(&pasta, |v| v.retain(|x| x.id != id)).is_err() {
        message_box(&tr("Não foi possível salvar. Tente de novo."), &titulo_app(), MB_OK | MB_ICONERROR);
        return;
    }
    // a sincronização do Safari não traz de volta de outro PC
    cofre::anotar_apagada(&pasta, &id);
    a().sel = None;
    carregar();
    if let Some(&k) = visiveis().first() {
        escolher(k);
    }
}
fn importar() {
    fechar_campo();
    let Some(f) = pick_file(false, &[("CSV", "*.csv")], Some("csv"), None) else { return };
    match cofre::importar_csv(&cofre::pasta_safari(), &f) {
        Ok(n) => {
            carregar();
            let m = format!("{} {n}\n\n{}", tr("Senhas importadas:"), tr("O arquivo CSV guarda as senhas sem proteção. Apague-o depois de importar."));
            message_box(&m, &titulo_app(), MB_OK | MB_ICONINFORMATION);
        }
        Err(_) => {
            message_box(&tr("Não foi possível importar o arquivo."), &titulo_app(), MB_OK | MB_ICONERROR);
        }
    }
}
fn copiar_senha() {
    let Some(k) = escolhida() else { return };
    if let Some(n) = cofre::copiar_segredo(wnd(), &a().itens[k].s.senha) {
        a().copiada = Some(n);
        a().aviso = tr("Senha copiada. Ela sai da área de transferência em 60 segundos.");
        unsafe {
            SetTimer(wnd(), T_AREA, 60_000, None);
        }
    }
}
fn copiar_usuario() {
    let Some(k) = escolhida() else { return };
    if clipboard_set_text(wnd(), &a().itens[k].s.usuario) {
        a().aviso = tr("Nome de usuário copiado.");
    }
}
fn limpar_area() {
    if let Some(n) = a().copiada.take() {
        cofre::limpar_se_igual(wnd(), n);
    }
}
fn abrir_site() {
    let Some(k) = escolhida() else { return };
    let url = cofre::endereco(&a().itens[k].s.site);
    // só páginas: um site guardado com outro esquema nunca vira um comando
    if url.starts_with("https://") || url.starts_with("http://") {
        shell_open(&url, None);
    }
}

fn agir(acao: Acao) {
    a().aviso.clear();
    match acao {
        Acao::Destrancar => {
            if a().estado == Estado::PedeConta {
                // sem campo aberto (clicou fora antes): abre de novo
                paint();
                abrir_conta();
            } else {
                destrancar();
            }
        }
        Acao::CampoConta => abrir_conta(),
        Acao::Todas | Acao::Seguranca => {
            a().seguranca = acao == Acao::Seguranca;
            a().form = None;
            a().rolagem = 0.0;
            let v = visiveis();
            if !escolhida().is_some_and(|k| v.contains(&k)) {
                a().sel = None;
                if let Some(&k) = v.first() {
                    escolher(k);
                }
            }
        }
        Acao::Busca => abrir_busca(),
        Acao::Nova => nova(),
        Acao::Importar => importar(),
        Acao::Trancar => trancar(),
        Acao::Linha(k) if k < a().itens.len() => {
            a().form = None;
            escolher(k);
        }
        Acao::Linha(_) => {}
        Acao::CopiarUsuario => copiar_usuario(),
        Acao::CopiarSenha => copiar_senha(),
        Acao::Mostrar => a().mostrar = !a().mostrar,
        Acao::Abrir => abrir_site(),
        Acao::Editar => editar(),
        Acao::Excluir => excluir(),
        Acao::Campo(c) => abrir_campo(c),
        Acao::Gerar => gerar(),
        Acao::MostrarForm => {
            if let Some(f) = &mut a().form {
                f.mostrar = !f.mostrar;
            }
        }
        Acao::Salvar => salvar(),
        Acao::Cancelar => a().form = None,
    }
    invalidate();
}

// ------------------------------------------------------------------ desenho
struct Cores {
    fundo: Cor,
    lateral: Cor,
    lista: Cor,
    cartao: Cor,
    campo: Cor,
    texto: Cor,
    cinza: Cor,
    linha: Cor,
    azul: Cor,
    vermelho: Cor,
    laranja: Cor,
}
fn cores() -> Cores {
    let e = dark();
    Cores {
        fundo: if e { rgb(30, 30, 30, 1.0) } else { rgb(246, 246, 246, 1.0) },
        lateral: sidebar_color(),
        lista: if e { rgb(38, 38, 40, 1.0) } else { rgb(255, 255, 255, 1.0) },
        cartao: if e { rgb(44, 44, 46, 1.0) } else { rgb(255, 255, 255, 1.0) },
        campo: if e { rgb(58, 58, 60, 1.0) } else { rgb(236, 236, 240, 1.0) },
        texto: if e { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) },
        cinza: if e { rgb(152, 152, 157, 1.0) } else { rgb(110, 110, 115, 1.0) },
        linha: if e { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.10) },
        azul: rgb(10, 132, 255, 1.0),
        vermelho: rgb(255, 69, 58, 1.0),
        laranja: rgb(255, 149, 0, 1.0),
    }
}
fn hit(acao: Acao, r: RectF) {
    a().hits.push((acao, r));
    if r.top < BARRA {
        bar_button(r);
    }
}
fn botao(acao: Acao, r: RectF, rotulo: &str, cor_texto: Cor, fundo: Cor) {
    fill(r, fundo, 6.0);
    text(rotulo, tf!(meio), r, cor_texto);
    hit(acao, r);
}
fn cor_do_nome(n: &str) -> Cor {
    let c = [rgb(255, 149, 0, 1.0), rgb(255, 45, 85, 1.0), rgb(175, 82, 222, 1.0), rgb(0, 122, 255, 1.0), rgb(52, 199, 89, 1.0), rgb(90, 200, 250, 1.0), rgb(142, 142, 147, 1.0)];
    c[(n.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 7) as usize]
}
fn inicial(n: &str) -> String {
    n.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}
fn cadeado(c: Ponto, k: f32, cor: Cor, fundo: Cor) {
    stroke_rect(rf(c.x - 11.0 * k, c.y - 22.0 * k, c.x + 11.0 * k, c.y + 6.0 * k), cor, 11.0 * k, 4.5 * k);
    fill(rf(c.x - 19.0 * k, c.y - 6.0 * k, c.x + 19.0 * k, c.y + 24.0 * k), cor, 6.0 * k);
    circle(pt(c.x, c.y + 7.0 * k), 4.0 * k, fundo, true, 1.0);
}

fn paint_trancado(c: &Cores) {
    let sz = size();
    let (cx, cy) = (sz.width / 2.0, sz.height / 2.0);
    circle(pt(cx, cy - 92.0), 48.0, c.campo, true, 1.0);
    cadeado(pt(cx, cy - 92.0), 1.1, c.cinza, c.campo);
    text(&tr("O Senhas está bloqueado"), tf!(grande), rf(0.0, cy - 30.0, sz.width, cy + 4.0), c.texto);
    match a().estado {
        Estado::Esperando => {
            text(&tr("Confirme que é você na janela do Windows Hello."), tf!(texto), rf(0.0, cy + 10.0, sz.width, cy + 34.0), c.cinza);
        }
        Estado::PedeConta => {
            text(&tr("Digite a senha da sua conta do Windows e aperte Enter."), tf!(texto), rf(0.0, cy + 10.0, sz.width, cy + 34.0), c.cinza);
            let r = rf(cx - 130.0, cy + 46.0, cx + 130.0, cy + 76.0);
            fill(r, c.campo, 6.0);
            hit(Acao::CampoConta, r);
            botao(Acao::Destrancar, rf(cx - 60.0, cy + 90.0, cx + 60.0, cy + 120.0), &tr("Desbloquear"), rgb(255, 255, 255, 1.0), c.azul);
            if a().conta_errada {
                text(&tr("Senha incorreta."), tf!(texto), rf(0.0, cy + 128.0, sz.width, cy + 152.0), c.vermelho);
            }
        }
        _ => {
            text(&tr("Use o Windows Hello ou a senha da sua conta para ver as senhas."), tf!(texto), rf(0.0, cy + 10.0, sz.width, cy + 34.0), c.cinza);
            botao(Acao::Destrancar, rf(cx - 60.0, cy + 48.0, cx + 60.0, cy + 78.0), &tr("Desbloquear"), rgb(255, 255, 255, 1.0), c.azul);
        }
    }
}

fn paint_lateral(c: &Cores) {
    let sz = size();
    fill(rf(0.0, 0.0, LATERAL, sz.height), c.lateral, 0.0);
    fill(rf(LATERAL - 0.5, 0.0, LATERAL, sz.height), c.linha, 0.0);
    let com_aviso = a().itens.iter().filter(|i| !avisos(i).is_empty()).count();
    let mut y = BARRA + 4.0;
    for (acao, rotulo, n, on) in [(Acao::Todas, tr("Todas"), a().itens.len(), !a().seguranca), (Acao::Seguranca, tr("Segurança"), com_aviso, a().seguranca)] {
        let r = rf(10.0, y, LATERAL - 10.0, y + 30.0);
        if on {
            fill(r, c.azul, 6.0);
        }
        let cor = if on { rgb(255, 255, 255, 1.0) } else { c.texto };
        text(&rotulo, tf!(corpo), rf(r.left + 10.0, r.top, r.right - 44.0, r.bottom), cor);
        text(&n.to_string(), tf!(rotulo), rf(r.right - 44.0, r.top, r.right - 10.0, r.bottom), if on { cor } else { c.cinza });
        hit(acao, r);
        y += 34.0;
    }
    for (k, (acao, rotulo)) in [(Acao::Importar, tr("Importar CSV…")), (Acao::Trancar, tr("Bloquear"))].into_iter().enumerate() {
        let y = sz.height - 70.0 + k as f32 * 30.0;
        let r = rf(10.0, y, LATERAL - 10.0, y + 26.0);
        text(&rotulo, tf!(corpo), rf(r.left + 10.0, r.top, r.right - 6.0, r.bottom), c.cinza);
        hit(acao, r);
    }
}

fn paint_lista(c: &Cores) {
    let sz = size();
    let (x0, x1) = (LATERAL, LATERAL + LISTA);
    fill(rf(x0, 0.0, x1, sz.height), c.lista, 0.0);
    fill(rf(x1 - 0.5, 0.0, x1, sz.height), c.linha, 0.0);
    let busca = rf(x0 + 10.0, 11.0, x1 - 50.0, 41.0);
    fill(busca, c.campo, 8.0);
    icon_search(pt(busca.left + 15.0, 26.0), c.cinza, 1.0);
    let q = a().busca.clone();
    text(&if q.is_empty() { tr("Buscar") } else { q.clone() }, tf!(corpo), rf(busca.left + 28.0, busca.top, busca.right - 6.0, busca.bottom), if q.is_empty() { c.cinza } else { c.texto });
    hit(Acao::Busca, busca);
    let mais = rf(x1 - 42.0, 10.0, x1 - 10.0, 42.0);
    glass_button(mais, dark(), false);
    icon_plus(pt(x1 - 26.0, 26.0), c.texto, 7.0);
    hit(Acao::Nova, mais);

    let v = visiveis();
    let alto = v.len() as f32 * LINHA + 8.0;
    a().rolagem = a().rolagem.clamp(0.0, (alto - (sz.height - BARRA)).max(0.0));
    push_clip(rf(x0, BARRA, x1, sz.height));
    let sel = escolhida();
    let mut y = BARRA + 4.0 - a().rolagem;
    for k in v.iter().copied() {
        let r = rf(x0 + 8.0, y, x1 - 8.0, y + LINHA);
        if r.bottom > BARRA && r.top < sz.height {
            let on = sel == Some(k) && a().form.as_ref().is_none_or(|f| f.de.is_some());
            if on {
                fill(r, c.azul, 8.0);
            }
            let i = &a().itens[k];
            let nome = nome_do_site(&i.s.site).to_string();
            let usuario = i.s.usuario.clone();
            let aviso = a().seguranca || !avisos(i).is_empty();
            let branco = rgb(255, 255, 255, 1.0);
            let av = pt(r.left + 24.0, y + LINHA / 2.0);
            circle(av, 16.0, cor_do_nome(&nome), true, 1.0);
            text(&inicial(&nome), tf!(inicial), rf(av.x - 16.0, av.y - 16.0, av.x + 16.0, av.y + 16.0), branco);
            text(&nome, tf!(forte), rf(r.left + 50.0, y + 7.0, r.right - 24.0, y + 26.0), if on { branco } else { c.texto });
            text(&usuario, tf!(pequeno), rf(r.left + 50.0, y + 26.0, r.right - 24.0, y + 44.0), if on { rgb(255, 255, 255, 0.8) } else { c.cinza });
            if aviso {
                circle(pt(r.right - 14.0, y + LINHA / 2.0), 4.0, if on { branco } else { c.laranja }, true, 1.0);
            }
            // a parte debaixo da barra é a busca
            hit(Acao::Linha(k), rf(r.left, r.top.max(BARRA), r.right, r.bottom));
        }
        y += LINHA;
    }
    pop_clip();
    if v.is_empty() {
        let t = if !a().busca.is_empty() {
            tr("Sem resultados")
        } else if a().seguranca {
            tr("Nenhum aviso de segurança")
        } else {
            tr("Nenhuma senha salva")
        };
        text(&t, tf!(texto), rf(x0, BARRA + 40.0, x1, BARRA + 70.0), c.cinza);
    }
}

fn paint_detalhe(c: &Cores) {
    let sz = size();
    let x0 = LATERAL + LISTA;
    let (l, r) = (x0 + 24.0, (sz.width - 24.0).min(x0 + 24.0 + 560.0));
    let branco = rgb(255, 255, 255, 1.0);
    if a().ilegivel {
        text(&tr("Um cofre de senhas não pôde ser aberto neste PC."), tf!(pequeno), rf(l, sz.height - 30.0, r, sz.height - 8.0), c.vermelho);
    } else if !a().aviso.is_empty() {
        let t = a().aviso.clone();
        text(&t, tf!(pequeno), rf(l, sz.height - 30.0, sz.width - 8.0, sz.height - 8.0), c.cinza);
    }
    if let Some(f) = a().form.clone() {
        text(&if f.de.is_some() { tr("Editar Senha") } else { tr("Nova Senha") }, tf!(titulo), rf(l, BARRA, r, BARRA + 34.0), c.texto);
        let mut y = BARRA + 48.0;
        for (k, rotulo) in [(C_SITE, tr("Site")), (C_USUARIO, tr("Nome de usuário")), (C_SENHA, tr("Senha"))] {
            text(&rotulo, tf!(pequeno), rf(l, y, r, y + 18.0), c.cinza);
            let campo = rf(l, y + 20.0, r, y + 52.0);
            fill(campo, c.cartao, 8.0);
            stroke_rect(campo, c.linha, 8.0, 1.0);
            let v = &f.campos[k];
            let mostra = if k == C_SENHA && !f.mostrar { "●".repeat(v.chars().count().min(32)) } else { v.clone() };
            if a().editando != Editando::Campo(k) {
                text(&mostra, if k == C_SENHA && f.mostrar { tf!(mono) } else { tf!(corpo) }, rf(campo.left + 10.0, campo.top, campo.right - 10.0, campo.bottom), c.texto);
            }
            hit(Acao::Campo(k), campo);
            y += 62.0;
        }
        botao(Acao::Gerar, rf(l, y, l + 170.0, y + 28.0), &tr("Gerar Senha Forte"), c.texto, c.campo);
        botao(Acao::MostrarForm, rf(l + 178.0, y, l + 278.0, y + 28.0), &if f.mostrar { tr("Ocultar") } else { tr("Mostrar") }, c.texto, c.campo);
        y += 44.0;
        if !f.erro.is_empty() {
            text(&f.erro, tf!(corpo), rf(l, y, r, y + 22.0), c.vermelho);
        }
        y += 28.0;
        botao(Acao::Salvar, rf(r - 100.0, y, r, y + 30.0), &tr("Salvar"), branco, c.azul);
        botao(Acao::Cancelar, rf(r - 208.0, y, r - 108.0, y + 30.0), &tr("Cancelar"), c.texto, c.campo);
        return;
    }
    let Some(k) = escolhida() else {
        text(&tr("Nenhuma senha selecionada"), tf!(texto), rf(x0, 0.0, sz.width, sz.height), c.cinza);
        return;
    };
    let editar = rf(sz.width - 92.0, 11.0, sz.width - 12.0, 41.0);
    botao(Acao::Editar, editar, &tr("Editar"), c.texto, c.campo);
    let i = &a().itens[k];
    let (nome, usuario, senha, perfil, mudado) = (nome_do_site(&i.s.site).to_string(), i.s.usuario.clone(), i.s.senha.clone(), i.perfil.clone(), i.s.mudado);
    let lista_avisos = avisos(i);
    let av = pt(l + 28.0, BARRA + 34.0);
    circle(av, 28.0, cor_do_nome(&nome), true, 1.0);
    text(&inicial(&nome), tf!(inicial_grande), rf(av.x - 28.0, av.y - 28.0, av.x + 28.0, av.y + 28.0), branco);
    text(&nome, tf!(titulo), rf(l + 72.0, BARRA + 6.0, r, BARRA + 40.0), c.texto);
    let quando = if mudado > 0 { format!("{} {}", tr("Alterada em"), data(mudado)) } else { String::new() };
    let sub = if perfil.is_empty() { quando } else { format!("{quando} · {} {perfil}", tr("Perfil")) };
    text(&sub, tf!(pequeno), rf(l + 72.0, BARRA + 40.0, r, BARRA + 62.0), c.cinza);

    let y = BARRA + 84.0;
    fill(rf(l, y, r, y + 132.0), c.cartao, 10.0);
    let campo = |k: f32, rotulo: String| {
        let ry = y + k * 44.0;
        if k > 0.0 {
            fill(rf(l + 12.0, ry, r, ry + 0.5), c.linha, 0.0);
        }
        text(&rotulo, tf!(corpo), rf(l + 14.0, ry, l + 110.0, ry + 44.0), c.cinza);
        ry
    };
    let pequeno = |acao: Acao, direita: f32, ry: f32, largura: f32, rotulo: String| {
        botao(acao, rf(direita - largura, ry + 9.0, direita, ry + 35.0), &rotulo, c.azul, c.campo);
    };
    let ry = campo(0.0, tr("Nome de usuário"));
    text(&if usuario.is_empty() { "—".to_string() } else { usuario.clone() }, tf!(corpo), rf(l + 110.0, ry, r - 90.0, ry + 44.0), c.texto);
    if !usuario.is_empty() {
        pequeno(Acao::CopiarUsuario, r - 10.0, ry, 70.0, tr("Copiar"));
    }
    let ry = campo(1.0, tr("Senha"));
    if a().mostrar {
        text(&senha, tf!(mono), rf(l + 110.0, ry, r - 170.0, ry + 44.0), c.texto);
    } else {
        text("●●●●●●●●", tf!(pequeno), rf(l + 110.0, ry, r - 170.0, ry + 44.0), c.texto);
    }
    pequeno(Acao::CopiarSenha, r - 10.0, ry, 70.0, tr("Copiar"));
    pequeno(Acao::Mostrar, r - 88.0, ry, 76.0, if a().mostrar { tr("Ocultar") } else { tr("Mostrar") });
    let ry = campo(2.0, tr("Site"));
    let endereco = cofre::endereco(&a().itens[k].s.site);
    text(&endereco, tf!(corpo), rf(l + 110.0, ry, r - 90.0, ry + 44.0), c.texto);
    pequeno(Acao::Abrir, r - 10.0, ry, 70.0, tr("Abrir"));

    let mut y = y + 148.0;
    if !lista_avisos.is_empty() {
        let h = 36.0 + lista_avisos.len() as f32 * 22.0;
        fill(rf(l, y, r, y + h), c.cartao, 10.0);
        circle(pt(l + 18.0, y + 19.0), 5.0, c.laranja, true, 1.0);
        text(&tr("Aviso de segurança"), tf!(forte), rf(l + 30.0, y + 8.0, r - 10.0, y + 30.0), c.texto);
        for (n, t) in lista_avisos.iter().enumerate() {
            let ry = y + 30.0 + n as f32 * 22.0;
            text(t, tf!(corpo), rf(l + 30.0, ry, r - 10.0, ry + 22.0), c.cinza);
        }
        y += h + 16.0;
    }
    botao(Acao::Excluir, rf(l, y, l + 140.0, y + 30.0), &tr("Excluir Senha"), c.vermelho, c.campo);
}

/// dia/mês/ano no formato do idioma
fn data(segundos: i64) -> String {
    let st = from_min(segundos / 60);
    comum::idioma::date(&st, comum::idioma::D_SHORT)
}

fn paint() {
    if !begin_paint() {
        return;
    }
    a().hits.clear();
    let c = cores();
    clear(c.fundo);
    if a().estado == Estado::Aberto {
        paint_lateral(&c);
        paint_lista(&c);
        paint_detalhe(&c);
    } else {
        paint_trancado(&c);
    }
    end_paint();
}

fn usado() {
    a().ultimo_uso = agora_ms();
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                fechar_campo();
                on_size(l);
                if w_.0 as u32 == SIZE_MINIMIZED {
                    trancar();
                }
                return LRESULT(0);
            }
            WM_DPICHANGED => {
                on_dpi(w_, l);
                return LRESULT(0);
            }
            WM_GETMINMAXINFO => {
                let k = sc();
                let p = &mut *(l.0 as *mut MINMAXINFO);
                p.ptMinTrackSize = POINT { x: (860.0 * k) as i32, y: (520.0 * k) as i32 };
                return LRESULT(0);
            }
            WM_ACTIVATE => {
                // o Safari pode ter guardado ou mudado uma senha
                if (w_.0 & 0xFFFF) as u32 != WA_INACTIVE && a().estado == Estado::Aberto {
                    usado();
                    carregar();
                    // as linhas desenhadas acompanham a lista nova antes do clique que ativou a janela
                    invalidate();
                    let _ = UpdateWindow(h);
                }
            }
            WM_CTLCOLOREDIT => {
                let fundo = if a().editando == Editando::Campo(0) || a().editando == Editando::Campo(1) || a().editando == Editando::Campo(2) {
                    if dark() { colorref(44, 44, 46) } else { colorref(255, 255, 255) }
                } else if dark() {
                    colorref(58, 58, 60)
                } else {
                    colorref(236, 236, 240)
                };
                return field_colors(HDC(w_.0 as *mut _), fundo);
            }
            // a busca filtra enquanto se digita
            WM_COMMAND if (w_.0 >> 16) as u32 == 0x0300 /* EN_CHANGE */ => {
                usado();
                if a().editando == Editando::Busca {
                    let campo = app2d::s().field.h;
                    if !campo.0.is_null() {
                        let mut b = [0u16; 256];
                        let n = GetWindowTextW(campo, &mut b);
                        a().busca = String::from_utf16_lossy(&b[..n.max(0) as usize]);
                        a().rolagem = 0.0;
                        invalidate();
                    }
                }
                return LRESULT(0);
            }
            WM_FIELDLOST => {
                let campo = app2d::s().field.h;
                if !campo.0.is_null() && GetFocus() != campo {
                    fechar_campo();
                }
                return LRESULT(0);
            }
            WM_HELLO => {
                let r = HELLO.lock().unwrap().take();
                let Some(r) = r else { return LRESULT(0) };
                if a().estado == Estado::Esperando {
                    match r {
                        Some(true) => aberto(),
                        Some(false) => a().estado = Estado::Trancado,
                        None => {
                            a().estado = Estado::PedeConta;
                            paint();
                            abrir_conta();
                        }
                    }
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_OUTRA_VEZ => {
                if a().estado == Estado::PedeConta && app2d::s().field.h.0.is_null() {
                    paint();
                    abrir_conta();
                }
                return LRESULT(0);
            }
            WM_PROXIMO => {
                if w_.0 < 3 {
                    abrir_campo(w_.0);
                } else {
                    salvar();
                }
                invalidate();
                return LRESULT(0);
            }
            WM_TIMER if w_.0 == T_OCIOSO => {
                if a().estado == Estado::Aberto && agora_ms().wrapping_sub(a().ultimo_uso) > OCIOSO_MS {
                    trancar();
                }
                return LRESULT(0);
            }
            WM_TIMER if w_.0 == T_AREA => {
                let _ = KillTimer(h, T_AREA);
                limpar_area();
                return LRESULT(0);
            }
            WM_WTSSESSION => {
                if w_.0 == WTS_LOCK {
                    trancar();
                }
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                usado();
            }
            WM_MOUSEWHEEL => {
                usado();
                let p = screen_to_client(h, l);
                let x = p.x as f32 / sc();
                if x >= LATERAL && x < LATERAL + LISTA {
                    fechar_campo();
                    a().rolagem = (a().rolagem - wheel_delta(w_) / 120.0 * LINHA).max(0.0);
                    invalidate();
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                usado();
                let s_ = sc();
                let (x, y) = (get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                // "Desbloquear" com a senha no campo: vale como o Enter (fechar o campo jogaria o texto fora)
                if a().editando == Editando::Conta && rect_de(Acao::Destrancar).is_some_and(|r| in_rect(&r, x, y)) {
                    let campo = app2d::s().field.h;
                    if !campo.0.is_null() {
                        let _ = SendMessageW(campo, WM_KEYDOWN, WPARAM(VK_RETURN.0 as usize), LPARAM(0));
                        return LRESULT(0);
                    }
                }
                let _ = SetFocus(h);
                fechar_campo();
                if let Some((acao, _)) = a().hits.iter().rev().find(|h| in_rect(&h.1, x, y)).copied() {
                    agir(acao);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                usado();
                let ctrl = key_down(VK_CONTROL.0);
                let k = w_.0 as u32;
                if ctrl && k == 'W' as u32 {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                } else if a().estado != Estado::Aberto {
                    if k == VK_RETURN.0 as u32 {
                        agir(Acao::Destrancar);
                    }
                } else if ctrl && k == 'N' as u32 {
                    agir(Acao::Nova);
                } else if ctrl && k == 'F' as u32 {
                    agir(Acao::Busca);
                } else if ctrl && k == 'L' as u32 {
                    trancar();
                } else if k == VK_ESCAPE.0 as u32 {
                    a().form = None;
                } else if k == VK_DELETE.0 as u32 && a().form.is_none() {
                    agir(Acao::Excluir);
                } else if (k == VK_UP.0 as u32 || k == VK_DOWN.0 as u32) && a().form.is_none() {
                    let v = visiveis();
                    if !v.is_empty() {
                        let i = escolhida().and_then(|e| v.iter().position(|&x| x == e)).map(|i| i as i32).unwrap_or(-1);
                        let i = (i + if k == VK_UP.0 as u32 { -1 } else { 1 }).clamp(0, v.len() as i32 - 1) as usize;
                        escolher(v[i]);
                        // a escolhida fica à vista
                        let topo = i as f32 * LINHA;
                        let alto = size().height - BARRA - 8.0;
                        a().rolagem = a().rolagem.min(topo).max(topo + LINHA - alto).max(0.0);
                    }
                }
                invalidate();
                return LRESULT(0);
            }
            WM_DESTROY => {
                limpar_area();
                let _ = WTSUnRegisterSessionNotification(h);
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
    // um Senhas só, como no Mac
    if !app2d::modo_foto() {
        if let Some(h) = find_window(CLASSE) {
            unsafe {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
            return;
        }
    }
    *A.get() = Some(App::default());
    let f = |s: f32, peso: DWRITE_FONT_WEIGHT, al: DWRITE_TEXT_ALIGNMENT, fam: Option<&str>| Some(fmt_full(s, peso, al, false, fam));
    use DWRITE_TEXT_ALIGNMENT_CENTER as C;
    use DWRITE_TEXT_ALIGNMENT_LEADING as L;
    let t = &mut a().tf;
    t.titulo = f(22.0, DWRITE_FONT_WEIGHT_BOLD, L, None);
    t.grande = f(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, C, None);
    t.corpo = f(13.0, DWRITE_FONT_WEIGHT_NORMAL, L, None);
    t.forte = f(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, L, None);
    t.meio = f(13.0, DWRITE_FONT_WEIGHT_MEDIUM, C, None);
    t.pequeno = f(12.0, DWRITE_FONT_WEIGHT_NORMAL, L, None);
    t.rotulo = f(12.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING, None);
    t.inicial = f(14.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, C, None);
    t.inicial_grande = f(24.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, C, None);
    t.mono = f(14.0, DWRITE_FONT_WEIGHT_NORMAL, L, Some("Consolas"));
    t.texto = f(13.0, DWRITE_FONT_WEIGHT_NORMAL, C, None);
    set_bar_sempre();
    set_bar_wanted(BARRA);
    let Some(h) = create_main(CLASSE, &titulo_app(), proc_, 980, 640) else { std::process::exit(1) };
    if app2d::modo_foto() {
        if tem_arg("--trancado") {
            a().estado = Estado::Trancado;
        } else {
            a().estado = Estado::Aberto;
            exemplo();
            let k = a().itens.iter().position(|i| i.s.site == "example.org").unwrap_or(0);
            escolher(k);
        }
    }
    show(h, SW_SHOWNORMAL);
    if !app2d::modo_foto() {
        unsafe {
            let _ = WTSRegisterSessionNotification(h, NOTIFY_FOR_THIS_SESSION);
            SetTimer(h, T_OCIOSO, 5_000, None);
        }
        destrancar();
    }
    std::process::exit(run());
}
