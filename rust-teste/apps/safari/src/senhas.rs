//! Senhas: o cofre do próprio Safari (o motor guarda as dele mas não deixa ler, listar nem exportar).
//!
//! - Arquivo `senhas.dat` no perfil, cifrado com o DPAPI (CryptProtectData: só a conta atual do Windows abre).
//! - Na página, um script avisa quando um formulário com senha é enviado (chrome.webview.postMessage); o Safari pergunta
//!   se guarda. Numa página do mesmo site, preenche usuário e senha quando o usuário clica no formulário.
//! - Ajustes > Senhas mostra a lista só depois do Windows Hello (rosto, digital ou PIN) ou da senha da conta.
//! - Importar: o CSV que o Chrome, o Edge e o Firefox exportam (name,url,username,password). As senhas guardadas no
//!   próprio Chrome ficam com ele: desde o Chrome 127 elas são cifradas para o Chrome ("app-bound").
//! - Sincronizar entre PCs (sincronia.rs): cifradas com uma frase que o usuário digita (o DPAPI só vale neste PC).

use std::path::PathBuf;
use std::time::SystemTime;

use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::app2d::{self, *};
use comum::*;
use serde_json::{json, Value};

use crate::texto::t;
use crate::{a, dados};

// o cofre (o arquivo, o DPAPI, o CSV) fica na crate `cofre`, junto com o app Senhas
pub use cofre::{de_json, dpapi_abrir, dpapi_cifrar, para_json, Senha};

// ------------------------------------------------------------------ o cofre do perfil
/// a última leitura: relida quando o perfil muda ou o arquivo muda (outra janela, o app Senhas, a sincronização)
static CACHE: Global<Option<(PathBuf, Option<(SystemTime, u64)>, Vec<Senha>)>> = Global::new(None);

fn marca(pasta: &std::path::Path) -> Option<(SystemTime, u64)> {
    std::fs::metadata(cofre::arquivo(pasta)).ok().and_then(|m| Some((m.modified().ok()?, m.len())))
}
pub fn todas() -> Vec<Senha> {
    let pasta = dados::pasta_do_perfil();
    let m = marca(&pasta);
    if let Some((p, n, v)) = CACHE.get().as_ref() {
        if *p == pasta && *n == m {
            return v.clone();
        }
    }
    match cofre::ler(&pasta) {
        Ok(v) => {
            *CACHE.get() = Some((pasta, m, v.clone()));
            v
        }
        Err(_) => Vec::new(),
    }
}
/// muda o cofre do perfil (lê do disco, aplica e grava de uma vez)
pub fn alterar(f: impl FnOnce(&mut Vec<Senha>)) {
    match cofre::alterar(&dados::pasta_do_perfil(), f) {
        Ok(_) => esquecer_cache(),
        Err(e) => crate::log(&format!("senhas: não gravou ({e:?})")),
    }
}
/// relê o arquivo da próxima vez
pub fn esquecer_cache() {
    *CACHE.get() = None;
}
/// guarda (ou troca a senha de) um usuário num site
pub fn guardar(site: &str, usuario: &str, senha: &str) {
    alterar(|v| cofre::guardar_em(v, site, usuario, senha));
}

// ------------------------------------------------------------------ na página
/// avisa o Safari quando um formulário com senha é enviado (o clique no botão, o Enter ou o submit)
pub const CAPTURA_JS: &str = r#"(()=>{if(window.__sfSenha)return;window.__sfSenha=1;
const pega=f=>{try{const ins=[...(f||document).querySelectorAll('input')];const p=ins.find(x=>x.type==='password'&&x.value);if(!p)return;
let u='';for(let k=ins.indexOf(p)-1;k>=0;k--){const x=ins[k];if(/^(text|email|tel|)$/.test(x.type)&&x.value){u=x.value;break}}
chrome.webview.postMessage(JSON.stringify({sf:'senha',u:u,p:p.value}))}catch(e){}};
addEventListener('submit',e=>pega(e.target),true);
addEventListener('click',e=>{const b=e.target&&e.target.closest&&e.target.closest('button,input[type=submit],[role=button]');if(b)pega(b.form||b.closest('form'))},true);
addEventListener('keydown',e=>{if(e.key==='Enter'&&e.target&&e.target.type==='password')pega(e.target.form)},true);})();"#;

/// a última senha que a página mandou (a mesma chega pelo clique e pelo submit: pergunta uma vez só)
static ULTIMA: Global<(String, String, String)> = Global::new((String::new(), String::new(), String::new()));

/// mensagem do CAPTURA_JS: `origem` é o endereço da página (o do motor, não o que a página diz)
pub fn mensagem(origem: &str, j: &Value) {
    if a().privado || !a().ajustes.autofill_senhas || !origem.starts_with("https://") && !origem.starts_with("http://") {
        return;
    }
    let Some(site) = dados::site_da_senha(origem) else { return };
    let usuario = j.get("u").and_then(|v| v.as_str()).unwrap_or_default().trim().to_string();
    let senha = j.get("p").and_then(|v| v.as_str()).unwrap_or_default().to_string();
    if senha.is_empty() || senha.len() > 512 || usuario.len() > 256 {
        return;
    }
    let chave = (site.clone(), usuario.clone(), senha.clone());
    if *ULTIMA.get() == chave {
        return;
    }
    *ULTIMA.get() = chave;
    if todas().iter().any(|s| s.site == site && s.usuario == usuario && s.senha == senha) || dados::senha_nunca(&site) {
        return;
    }
    crate::web::postar(crate::web::Ev::SalvarSenha(site, usuario, senha));
}

/// a pergunta do Safari: "Salvar a senha?" (ou "Atualizar?"), com Nunca para este site
pub fn perguntar_salvar(site: &str, usuario: &str, senha: &str) {
    let existe = todas().iter().any(|s| s.site == site && s.usuario == usuario);
    let quem = if usuario.is_empty() { site.to_string() } else { format!("{usuario} — {site}") };
    let q = format!("{}\n\n{quem}\n\n{}", if existe { t("Update the saved password?") } else { t("Would you like to save this password?") }, t("Choose Cancel to never save passwords for this website."));
    match message_box(&q, "Safari", MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES => guardar(site, usuario, senha),
        IDCANCEL => dados::marcar_senha_nunca(site),
        _ => {}
    }
}

/// página carregada: deixa pronto o preenchimento do usuário e da senha guardados para o site (o de uso mais recente).
/// Só preenche quando o usuário clica (ou chega com o Tab) num campo do formulário: um script escondido na página não
/// recebe a senha sozinho. O script confere a origem de novo: a página pode ter mudado entre o aviso e ele rodar
pub fn preencher(wv: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2, url: &str) {
    if a().privado || !a().ajustes.autofill_senhas {
        return;
    }
    let (Some(site), Some(origem)) = (dados::site_da_senha(url), dados::origem(url)) else { return };
    let Some(s) = todas().into_iter().filter(|s| s.site == site).max_by_key(|s| s.mudado) else { return };
    let d = json!({ "u": s.usuario, "p": s.senha, "o": origem }).to_string();
    crate::web::script(wv, &PREENCHE_JS.replace("__DADOS__", &d), |_| {});
}
/// `isTrusted`: só o clique e a tecla de verdade (os que a página inventa não valem)
const PREENCHE_JS: &str = r#"(d=>{if(location.origin!==d.o)return;
const vis=x=>x.offsetParent!==null;
const set=(el,v)=>{const s=Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set;s.call(el,v);el.dispatchEvent(new Event('input',{bubbles:true}));el.dispatchEvent(new Event('change',{bubbles:true}))};
const quer=e=>{if(!e.isTrusted)return;const el=e.type==='keyup'?document.activeElement:e.composedPath()[0];
if(!(el instanceof HTMLInputElement)||e.type==='keyup'&&e.key!=='Tab')return;
const ins=[...document.querySelectorAll('input')];const p=ins.find(x=>x.type==='password'&&!x.value&&vis(x));if(!p)return;
let u=null;for(let k=ins.indexOf(p)-1;k>=0;k--){const x=ins[k];if(/^(text|email|tel|)$/.test(x.type)&&vis(x)){u=x;break}}
if(el!==p&&el!==u)return;
if(u&&u.value&&d.u&&u.value.trim()!==d.u)return;
removeEventListener('pointerup',quer,true);removeEventListener('keyup',quer,true);
if(u&&!u.value&&d.u)set(u,d.u);set(p,d.p)};
addEventListener('pointerup',quer,true);addEventListener('keyup',quer,true)})(__DADOS__)"#;

// ------------------------------------------------------------------ CSV (Chrome, Edge, Firefox)
/// importa um CSV; devolve quantas senhas entraram (as iguais não repetem; as mudadas atualizam)
pub fn importar_csv(caminho: &str) -> usize {
    let n = cofre::importar_csv(&dados::pasta_do_perfil(), caminho).unwrap_or(0);
    esquecer_cache();
    n
}

// ------------------------------------------------------------------ desbloquear para ver
/// até quando a lista fica aberta depois do Windows Hello (tick em ms; 5 minutos)
static ABERTA_ATE: Global<u32> = Global::new(0);
/// as senhas que o usuário mandou mostrar (ids)
static MOSTRANDO: Global<Vec<String>> = Global::new(Vec::new());

pub fn aberta() -> bool {
    let ate = *ABERTA_ATE.get();
    ate != 0 && crate::tick().wrapping_sub(ate) > u32::MAX / 2
}
pub fn trancar() {
    *ABERTA_ATE.get() = 0;
    MOSTRANDO.get().clear();
}
fn abrir_por_5_min() {
    *ABERTA_ATE.get() = crate::tick().wrapping_add(5 * 60 * 1000).max(1);
}
pub fn mostrando(id: &str) -> bool {
    MOSTRANDO.get().iter().any(|x| x == id)
}

/// Ajustes > Senhas > Desbloquear: o Windows Hello numa thread (a janela do Windows é de outro processo); a resposta
/// volta por Ev::Desbloqueio. Sem o Hello, a senha da conta do Windows num campo mascarado
pub fn desbloquear(r: RectF) {
    let h = a().hwnd.0 as isize;
    let mensagem = t("Safari wants to show your saved passwords.");
    std::thread::spawn(move || {
        let resposta = cofre::pedir_hello(h, &mensagem);
        crate::web::postar_em(HWND(h as *mut _), crate::web::Ev::Desbloqueio(resposta, r.left, r.top, r.right, r.bottom));
    });
}
/// a resposta do Windows Hello (None: sem Hello, pede a senha da conta)
pub fn resposta_desbloqueio(ok: Option<bool>, r: RectF) {
    match ok {
        Some(true) => {
            abrir_por_5_min();
            crate::invalidar();
        }
        Some(false) => {}
        None => pedir_senha_da_conta(r),
    }
}
fn pedir_senha_da_conta(r: RectF) {
    app2d::field_open(r, "", 13.0, false, |texto, tecla| {
        if tecla == 0x0D && !texto.is_empty() {
            if cofre::confere_senha_da_conta(&texto) {
                abrir_por_5_min();
            } else {
                message_box(&t("The password is incorrect."), "Safari", MB_OK | MB_ICONWARNING);
            }
            crate::invalidar();
        }
    });
    // o campo mostra bolinhas no lugar das letras
    let fh = app2d::s().field.h;
    if !fh.0.is_null() {
        unsafe {
            let _ = SendMessageW(fh, 0x00CC /* EM_SETPASSWORDCHAR */, WPARAM(0x25CF), LPARAM(0));
        }
    }
}
// ------------------------------------------------------------------ Ajustes > Senhas
/// os botões da lista: 10000+i copiar, 12000+i mostrar/esconder, 14000+i editar, 16000+i apagar
pub const MAX_LISTA: usize = 1500;
pub fn acao_ajustes(k: u16, r: RectF) {
    if !aberta() {
        return;
    }
    let mut v = todas();
    v.sort_by(|x, y| x.site.cmp(&y.site).then(x.usuario.cmp(&y.usuario)));
    let i = (k % 2000) as usize;
    let Some(s) = v.get(i).cloned() else { return };
    abrir_por_5_min();
    match k {
        10000..=11999 => {
            // fora do histórico da área de transferência
            let _ = cofre::copiar_segredo(a().hwnd, &s.senha);
        }
        12000..=13999 => {
            let m = MOSTRANDO.get();
            if let Some(p) = m.iter().position(|x| *x == s.id) {
                m.remove(p);
            } else {
                m.push(s.id.clone());
            }
        }
        14000..=15999 => {
            let id = s.id.clone();
            app2d::field_open(r, &s.senha, 13.0, false, move |texto, tecla| {
                if tecla == 0x0D && !texto.is_empty() {
                    alterar(|v| {
                        if let Some(x) = v.iter_mut().find(|x| x.id == id) {
                            x.senha = texto;
                            x.mudado = dados::agora();
                        }
                    });
                    crate::invalidar();
                }
            });
        }
        16000..=17999 => {
            let q = format!("{} “{}” — {}?", t("Delete the password for"), if s.usuario.is_empty() { "—" } else { &s.usuario }, s.site);
            if message_box(&q, "Safari", MB_OKCANCEL | MB_ICONQUESTION) == IDOK {
                alterar(|v| v.retain(|x| x.id != s.id));
                // a sincronização não traz de volta o que foi apagado aqui
                dados::anotar_senha_apagada(&s.id);
            }
        }
        _ => {}
    }
    crate::invalidar();
}
/// a lista da página Senhas (já ordenada como os botões esperam)
pub fn lista_ordenada() -> Vec<Senha> {
    let mut v = todas();
    v.sort_by(|x, y| x.site.cmp(&y.site).then(x.usuario.cmp(&y.usuario)));
    v.truncate(MAX_LISTA);
    v
}
/// Ajustes > Senhas > Importar: escolhe o CSV
pub fn escolher_csv() {
    if let Some(f) = pick_file(false, &[("CSV", "*.csv")], Some("csv"), None) {
        let n = importar_csv(&f);
        message_box(&format!("{} {n}", t("Passwords imported:")), "Safari", MB_OK | MB_ICONINFORMATION);
        crate::invalidar();
    }
}
