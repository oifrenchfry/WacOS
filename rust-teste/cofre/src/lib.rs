//! O cofre de senhas do WacOS, usado pelo Safari e pelo app Senhas.
//!
//! - `senhas.dat` na pasta de cada perfil do Safari, cifrado com o DPAPI (CryptProtectData: só a conta atual do
//!   Windows abre). O DPAPI não separa programas: a confirmação (Windows Hello ou senha da conta) protege a tela,
//!   não o arquivo contra outros programas da mesma conta.
//! - Toda mudança é ler, mudar e gravar de uma vez, com uma trava entre os processos (`alterar`): o Safari e o
//!   Senhas podem estar abertos juntos.
//! - Um arquivo que não decifra nunca é sobrescrito: fica guardado como `senhas-ilegivel-<data>.dat`.

use std::path::{Path, PathBuf};

use comum::windows::core::*;
use comum::windows::Foundation::IAsyncOperation;
use comum::windows::Security::Credentials::UI::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Security::Cryptography::*;
use comum::windows::Win32::Security::*;
use comum::windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use comum::windows::Win32::System::DataExchange::*;
use comum::windows::Win32::System::Memory::*;
use comum::windows::Win32::System::Threading::*;
use comum::windows::Win32::System::WinRT::IUserConsentVerifierInterop;
use comum::windows::Win32::System::WindowsProgramming::GetUserNameW;
use comum::{from_w, pc, wz};
use serde_json::{json, Value};

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Senha {
    /// identidade estável (para sincronizar entre PCs sem duplicar)
    pub id: String,
    /// o site (`site_da_senha`: o domínio sem "www."; fora do HTTPS na porta padrão, a origem inteira)
    pub site: String,
    pub usuario: String,
    pub senha: String,
    /// última mudança (segundos desde 1970)
    pub mudado: i64,
}

pub fn agora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn aleatorio(b: &mut [u8]) -> bool {
    unsafe { BCryptGenRandom(None, b, BCRYPT_USE_SYSTEM_PREFERRED_RNG).is_ok() }
}

pub fn novo_id() -> String {
    let mut b = [0u8; 12];
    let _ = aleatorio(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ------------------------------------------------------------------ DPAPI
pub fn dpapi_cifrar(b: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let entrada = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
        let mut saida = CRYPT_INTEGER_BLOB::default();
        CryptProtectData(&entrada, w!("Safari"), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida).ok()?;
        let v = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(saida.pbData as *mut _));
        Some(v)
    }
}
pub fn dpapi_abrir(b: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let entrada = CRYPT_INTEGER_BLOB { cbData: b.len() as u32, pbData: b.as_ptr() as *mut u8 };
        let mut saida = CRYPT_INTEGER_BLOB::default();
        CryptUnprotectData(&entrada, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut saida).ok()?;
        let v = std::slice::from_raw_parts(saida.pbData, saida.cbData as usize).to_vec();
        let _ = LocalFree(HLOCAL(saida.pbData as *mut _));
        Some(v)
    }
}

// ------------------------------------------------------------------ o site de um endereço
/// (esquema, máquina, porta) de um endereço http(s), em minúsculas; None para o resto. A máquina IPv6 fica com os colchetes
fn partes(url: &str) -> Option<(String, String, u16)> {
    let (esquema, resto) = url.split_once("://")?;
    let esquema = esquema.to_ascii_lowercase();
    let padrao = match esquema.as_str() {
        "https" => 443,
        "http" => 80,
        _ => return None,
    };
    let h = resto.split(['/', '\\', '?', '#']).next()?;
    let h = h.rsplit('@').next()?;
    let (maq, porta) = if h.starts_with('[') {
        let fim = h.find(']')?;
        (&h[..=fim], h[fim + 1..].strip_prefix(':'))
    } else {
        h.split_once(':').map_or((h, None), |(m, p)| (m, Some(p)))
    };
    let porta = match porta {
        None | Some("") => padrao,
        Some(p) => p.parse().ok()?,
    };
    (!maq.is_empty()).then(|| (esquema, maq.to_lowercase(), porta))
}
/// a origem como o location.origin da página a escreve (sem a porta padrão)
pub fn origem(url: &str) -> Option<String> {
    let (esquema, maq, porta) = partes(url)?;
    let padrao = if esquema == "https" { 443 } else { 80 };
    Some(if porta == padrao { format!("{esquema}://{maq}") } else { format!("{esquema}://{maq}:{porta}") })
}
/// a chave de um site no cofre de senhas. HTTPS na porta padrão: só o domínio, sem "www." (o que o cofre sempre
/// guardou). HTTP ou outra porta: a origem inteira, para a senha de https://banco.com nunca servir em http://banco.com
/// (qualquer um na mesma rede lê a página sem cifra) nem em banco.com:8443
pub fn site_da_senha(url: &str) -> Option<String> {
    let (esquema, maq, porta) = partes(url)?;
    if esquema == "https" && porta == 443 {
        return Some(maq.strip_prefix("www.").unwrap_or(&maq).to_string());
    }
    origem(url)
}
/// o que a pessoa digitou no campo "Site" ("exemplo.com", "https://www.exemplo.com/entrar"): a chave do cofre.
/// Sem esquema conta como HTTPS. None: não parece um endereço
pub fn site_digitado(t: &str) -> Option<String> {
    let t = t.trim();
    if t.is_empty() || t.contains(char::is_whitespace) {
        return None;
    }
    site_da_senha(&if t.contains("://") { t.to_string() } else { format!("https://{t}") })
}
/// o endereço para abrir o site de uma entrada
pub fn endereco(site: &str) -> String {
    if site.contains("://") {
        site.to_string()
    } else {
        format!("https://{site}")
    }
}

// ------------------------------------------------------------------ as pastas
/// %APPDATA%\Shell\Safari (o perfil "Personal")
pub fn pasta_safari() -> PathBuf {
    comum::data_path("Safari")
}
/// ("" para o Personal, nome do perfil) e a pasta de cada cofre que existe ou pode existir
pub fn perfis() -> Vec<(String, PathBuf)> {
    let raiz = pasta_safari();
    let mut v = vec![(String::new(), raiz.clone())];
    if let Ok(rd) = std::fs::read_dir(raiz.join("perfis")) {
        let mut outros: Vec<(String, PathBuf)> = rd.flatten().filter(|e| arquivo(&e.path()).is_file()).map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect();
        outros.sort();
        v.extend(outros);
    }
    v
}
pub fn arquivo(pasta: &Path) -> PathBuf {
    pasta.join("senhas.dat")
}

// ------------------------------------------------------------------ o arquivo
pub fn para_json(v: &[Senha]) -> Value {
    Value::Array(v.iter().map(|s| json!({ "id": s.id, "site": s.site, "usuario": s.usuario, "senha": s.senha, "mudado": s.mudado })).collect())
}
pub fn de_json(j: &Value) -> Vec<Senha> {
    let txt = |x: &Value, k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
    j.as_array()
        .map(|a_| {
            a_.iter()
                .map(|x| Senha { id: txt(x, "id"), site: txt(x, "site"), usuario: txt(x, "usuario"), senha: txt(x, "senha"), mudado: x.get("mudado").and_then(|v| v.as_i64()).unwrap_or(0) })
                .filter(|s| !s.site.is_empty() && !s.senha.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Erro {
    /// não deu para ler o arquivo agora (em uso, sem permissão): nada é gravado
    Ler,
    /// o arquivo existe mas não decifra (outra conta, PC formatado, arquivo estragado)
    Ilegivel,
    Gravar,
}

/// as senhas de uma pasta; sem arquivo, lista vazia
pub fn ler(pasta: &Path) -> std::result::Result<Vec<Senha>, Erro> {
    let b = match std::fs::read(arquivo(pasta)) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(_) => return Err(Erro::Ler),
    };
    dpapi_abrir(&b)
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(Value::is_array)
        .map(|j| de_json(&j))
        .ok_or(Erro::Ilegivel)
}

/// uma mudança por vez entre os programas (Safari, Senhas)
fn travado<T>(f: impl FnOnce() -> T) -> Option<T> {
    unsafe {
        let m = CreateMutexW(None, false, w!("Local\\WacOSCofreSenhas")).ok()?;
        let r = WaitForSingleObject(m, 5000);
        // abandonado: quem tinha a trava fechou no meio; o arquivo é trocado de uma vez, então está inteiro
        let r = (r == WAIT_OBJECT_0 || r == WAIT_ABANDONED).then(|| {
            let v = f();
            let _ = ReleaseMutex(m);
            v
        });
        let _ = CloseHandle(m);
        r
    }
}

fn gravar_arquivo(pasta: &Path, v: &[Senha]) -> std::result::Result<(), Erro> {
    let c = dpapi_cifrar(para_json(v).to_string().as_bytes()).ok_or(Erro::Gravar)?;
    std::fs::create_dir_all(pasta).map_err(|_| Erro::Gravar)?;
    let p = arquivo(pasta);
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, c).map_err(|_| Erro::Gravar)?;
    // um antivírus ou outra leitura segura o arquivo por um instante: tenta de novo
    for k in 0..10 {
        if std::fs::rename(&tmp, &p).is_ok() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(20 * (k + 1)));
    }
    let _ = std::fs::remove_file(&tmp);
    Err(Erro::Gravar)
}

/// lê o que está no disco, aplica `f` e grava. Devolve a lista como ficou
pub fn alterar(pasta: &Path, f: impl FnOnce(&mut Vec<Senha>)) -> std::result::Result<Vec<Senha>, Erro> {
    travado(|| {
        let mut v = match ler(pasta) {
            Ok(v) => v,
            Err(Erro::Ilegivel) => {
                std::fs::rename(arquivo(pasta), pasta.join(format!("senhas-ilegivel-{}.dat", agora()))).map_err(|_| Erro::Gravar)?;
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        let antes = v.clone();
        f(&mut v);
        if v != antes {
            gravar_arquivo(pasta, &v)?;
        }
        Ok(v)
    })
    .unwrap_or(Err(Erro::Gravar))
}

/// guarda (ou troca a senha de) um usuário num site
pub fn guardar_em(v: &mut Vec<Senha>, site: &str, usuario: &str, senha: &str) {
    if let Some(s) = v.iter_mut().find(|s| s.site == site && s.usuario == usuario) {
        if s.senha != senha {
            s.senha = senha.to_string();
            s.mudado = agora();
        }
    } else {
        v.push(Senha { id: novo_id(), site: site.into(), usuario: usuario.into(), senha: senha.into(), mudado: agora() });
    }
}

/// as senhas apagadas neste PC (ids, em `senhas_apagadas.txt`): a sincronização não as traz de volta de outro PC
pub fn apagadas(pasta: &Path) -> Vec<String> {
    std::fs::read_to_string(pasta.join("senhas_apagadas.txt")).unwrap_or_default().lines().filter(|x| !x.trim().is_empty()).map(str::to_string).collect()
}
pub fn anotar_apagada(pasta: &Path, id: &str) {
    let _ = travado(|| {
        let mut v = apagadas(pasta);
        if !v.iter().any(|x| x == id) {
            v.push(id.to_string());
            let p = pasta.join("senhas_apagadas.txt");
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, v.join("\r\n") + "\r\n").is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    });
}

// ------------------------------------------------------------------ CSV (Chrome, Edge, Firefox, Senhas da Apple)
/// uma linha de CSV com aspas ("a,b" e "" dentro)
fn campos_csv(linha: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut cur = String::new();
    let mut aspas = false;
    let mut it = linha.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if aspas && it.peek() == Some(&'"') => {
                cur.push('"');
                it.next();
            }
            '"' => aspas = !aspas,
            ',' if !aspas => v.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    v.push(cur);
    v
}
/// junta as linhas (um campo entre aspas pode ter quebra de linha)
fn linhas_csv(s: &str) -> Vec<String> {
    let mut v = Vec::new();
    let mut cur = String::new();
    let mut aspas = false;
    for c in s.chars() {
        if c == '"' {
            aspas = !aspas;
        }
        if (c == '\n' || c == '\r') && !aspas {
            if !cur.trim().is_empty() {
                v.push(std::mem::take(&mut cur));
            }
            cur.clear();
            continue;
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        v.push(cur);
    }
    v
}
/// (site, usuário, senha) de cada linha que serve de um CSV exportado
pub fn ler_csv(texto: &str) -> Vec<(String, String, String)> {
    let linhas = linhas_csv(texto.strip_prefix('\u{feff}').unwrap_or(texto));
    let Some(cab) = linhas.first() else { return Vec::new() };
    let cab: Vec<String> = campos_csv(cab).iter().map(|x| x.trim().to_lowercase()).collect();
    let col = |nomes: &[&str]| cab.iter().position(|c| nomes.contains(&c.as_str()));
    let (Some(cu), Some(cs)) = (col(&["url", "origin", "website", "login_uri"]), col(&["password", "login_password"])) else { return Vec::new() };
    let cn = col(&["username", "login_username", "user"]);
    linhas
        .iter()
        .skip(1)
        .filter_map(|l| {
            let f = campos_csv(l);
            let url = f.get(cu).cloned().unwrap_or_default();
            let senha = f.get(cs).cloned().unwrap_or_default();
            let usuario = cn.and_then(|k| f.get(k).cloned()).unwrap_or_default();
            // alguns gerenciadores exportam só o domínio ("exemplo.com"): conta como HTTPS
            let url = if url.contains("://") || url.is_empty() { url } else { format!("https://{url}") };
            let site = site_da_senha(&url)?;
            (!senha.is_empty()).then_some((site, usuario, senha))
        })
        .collect()
}
/// junta o CSV no cofre; devolve quantas senhas entraram (as iguais não repetem; as mudadas atualizam)
pub fn juntar_csv(v: &mut Vec<Senha>, linhas: &[(String, String, String)]) -> usize {
    let mut n = 0;
    for (site, usuario, senha) in linhas {
        let antes = v.iter().find(|x| x.site == *site && x.usuario == *usuario).map(|x| x.senha.clone());
        if antes.as_deref() != Some(senha) {
            guardar_em(v, site, usuario, senha);
            n += 1;
        }
    }
    n
}
/// importa o CSV de um arquivo para o cofre da pasta
pub fn importar_csv(pasta: &Path, caminho: &str) -> std::result::Result<usize, Erro> {
    let b = std::fs::read(caminho).map_err(|_| Erro::Ler)?;
    let linhas = ler_csv(&String::from_utf8_lossy(&b));
    let mut n = 0;
    alterar(pasta, |v| n = juntar_csv(v, &linhas))?;
    Ok(n)
}

// ------------------------------------------------------------------ senhas novas e avisos
const MINUSCULAS: &[u8] = b"abcdefghijkmnopqrstuvwxyz";
const MAIUSCULAS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ";
const DIGITOS: &[u8] = b"23456789";

/// um número de 0 a n-1 sem viés (n até 256)
fn sorteio(n: usize) -> Option<usize> {
    let limite = 256 - 256 % n;
    loop {
        let mut b = [0u8; 1];
        if !aleatorio(&mut b) {
            return None;
        }
        if (b[0] as usize) < limite {
            return Some(b[0] as usize % n);
        }
    }
}
/// uma senha forte no formato da Apple: três grupos de seis, com uma maiúscula e um dígito ("kf7mhq-vrtbzp-Ydcauw")
pub fn gerar_senha() -> Option<String> {
    let mut s: Vec<u8> = Vec::with_capacity(18);
    for _ in 0..18 {
        s.push(MINUSCULAS[sorteio(MINUSCULAS.len())?]);
    }
    let i = sorteio(18)?;
    let j = (i + 1 + sorteio(17)?) % 18;
    s[i] = MAIUSCULAS[sorteio(MAIUSCULAS.len())?];
    s[j] = DIGITOS[sorteio(DIGITOS.len())?];
    Some(s.chunks(6).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-"))
}

/// curta, só números, um caractere repetido ou das mais usadas
pub fn fraca(senha: &str) -> bool {
    const COMUNS: &[&str] = &["password", "password1", "password123", "passw0rd", "12345678", "123456789", "1234567890", "qwerty123", "qwertyuiop", "iloveyou", "11111111", "abc12345", "admin123", "welcome1", "senha123", "mudar123"];
    let n = senha.chars().count();
    n < 8 || (n < 12 && senha.chars().all(|c| c.is_ascii_digit())) || senha.chars().all(|c| Some(c) == senha.chars().next()) || COMUNS.contains(&senha.to_lowercase().as_str())
}

// ------------------------------------------------------------------ quem está no PC
/// pede o Windows Hello (rosto, digital ou PIN) para a janela. Bloqueia: chame numa thread.
/// None: o PC não tem o Hello (peça a senha da conta)
pub fn pedir_hello(janela: isize, mensagem: &str) -> Option<bool> {
    (|| -> Result<Option<bool>> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let disponivel = UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.get()).is_ok_and(|v| v == UserConsentVerifierAvailability::Available);
        if !disponivel {
            return Ok(None);
        }
        let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
        let op: IAsyncOperation<UserConsentVerificationResult> = unsafe { interop.RequestVerificationForWindowAsync(HWND(janela as *mut _), &HSTRING::from(mensagem))? };
        Ok(Some(op.get()? == UserConsentVerificationResult::Verified))
    })()
    .unwrap_or(Some(false))
}
/// confere a senha da conta atual do Windows (conta Microsoft: "MicrosoftAccount\e-mail", como a tela de bloqueio)
pub fn confere_senha_da_conta(senha: &str) -> bool {
    use comum::windows::Win32::NetworkManagement::NetManagement::*;
    unsafe {
        let mut u = [0u16; 256];
        let mut n = u.len() as u32;
        if GetUserNameW(PWSTR(u.as_mut_ptr()), &mut n).is_err() {
            return false;
        }
        let usuario = from_w(&u);
        let mut msa = String::new();
        let mut p24: *mut u8 = std::ptr::null_mut();
        if NetUserGetInfo(None, PCWSTR(u.as_ptr()), 24, &mut p24) == NERR_Success && !p24.is_null() {
            let ui24 = &*(p24 as *const USER_INFO_24);
            if ui24.usri24_internet_identity.as_bool() && !ui24.usri24_internet_principal_name.is_null() {
                msa = ui24.usri24_internet_principal_name.to_string().unwrap_or_default();
            }
            NetApiBufferFree(Some(p24 as *const _));
        }
        let (quem, dominio) = if msa.is_empty() { (usuario, Some(".".to_string())) } else { (format!("MicrosoftAccount\\{msa}"), None) };
        let mut pw: Vec<u16> = senha.encode_utf16().collect();
        pw.push(0);
        let dw = dominio.map(|d| wz(&d));
        let mut tok = HANDLE::default();
        let r = LogonUserW(pc(&wz(&quem)), dw.as_ref().map(|d| pc(d)).unwrap_or(PCWSTR::null()), PCWSTR(pw.as_ptr()), LOGON32_LOGON_INTERACTIVE, LOGON32_PROVIDER_DEFAULT, &mut tok);
        for c in pw.iter_mut() {
            std::ptr::write_volatile(c, 0);
        }
        if !tok.is_invalid() {
            let _ = CloseHandle(tok);
        }
        r.is_ok()
    }
}

// ------------------------------------------------------------------ a área de transferência
/// copia uma senha marcada para ficar fora do histórico da área de transferência (o do WacOS e o do Windows) e da
/// nuvem. Devolve o número de sequência, para `limpar_se_igual` apagar depois
pub fn copiar_segredo(dono: HWND, s: &str) -> Option<u32> {
    unsafe fn por(formato: u32, bytes: &[u8]) -> bool {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) else { return false };
        let p = GlobalLock(g) as *mut u8;
        if p.is_null() {
            return false;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
        let _ = GlobalUnlock(g);
        SetClipboardData(formato, HANDLE(g.0)).is_ok()
    }
    let texto: Vec<u8> = wz(s).iter().flat_map(|c| c.to_le_bytes()).collect();
    unsafe {
        OpenClipboard(dono).ok()?;
        let _ = EmptyClipboard();
        // as marcas entram antes do texto: quem lê o texto já as encontra
        let zero = 0u32.to_le_bytes();
        let marcas = por(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")), &zero)
            && por(RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")), &zero)
            && por(RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")), &zero);
        let ok = marcas && por(13 /* CF_UNICODETEXT */, &texto);
        let _ = CloseClipboard();
        ok.then(|| GetClipboardSequenceNumber())
    }
}
/// apaga a área de transferência se ela ainda é a cópia de `copiar_segredo`
pub fn limpar_se_igual(dono: HWND, sequencia: u32) {
    unsafe {
        if GetClipboardSequenceNumber() == sequencia && OpenClipboard(dono).is_ok() {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("wacos-cofre-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn grava_e_le() {
        let p = pasta("grava");
        assert_eq!(ler(&p), Ok(Vec::new()));
        alterar(&p, |v| guardar_em(v, "exemplo.com", "eu", "s3gr3d0")).unwrap();
        alterar(&p, |v| guardar_em(v, "exemplo.com", "eu", "outra")).unwrap();
        let v = ler(&p).unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].senha, "outra");
        // cifrado no disco
        let b = std::fs::read(arquivo(&p)).unwrap();
        assert!(!b.windows(11).any(|w| w == b"exemplo.com"));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn arquivo_estragado_fica_guardado() {
        let p = pasta("estragado");
        std::fs::write(arquivo(&p), b"lixo").unwrap();
        assert_eq!(ler(&p), Err(Erro::Ilegivel));
        alterar(&p, |v| guardar_em(v, "a.com", "u", "nova")).unwrap();
        assert_eq!(ler(&p).unwrap().len(), 1);
        let guardado = std::fs::read_dir(&p).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("senhas-ilegivel-")).expect("o antigo");
        assert_eq!(std::fs::read(guardado.path()).unwrap(), b"lixo");
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn apagadas_sem_repetir() {
        let p = pasta("apagadas");
        anotar_apagada(&p, "1");
        anotar_apagada(&p, "2");
        anotar_apagada(&p, "1");
        assert_eq!(apagadas(&p), ["1", "2"]);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn sites() {
        assert_eq!(site_digitado(" www.Exemplo.com/entrar ").as_deref(), Some("exemplo.com"));
        assert_eq!(site_digitado("http://roteador.local").as_deref(), Some("http://roteador.local"));
        assert_eq!(site_digitado("dois nomes"), None);
        assert_eq!(site_digitado(""), None);
        assert_eq!(endereco("exemplo.com"), "https://exemplo.com");
        assert_eq!(endereco("http://roteador.local"), "http://roteador.local");
    }

    #[test]
    fn csv() {
        let t = "\u{feff}name,url,username,password\r\n\"A, B\",https://www.a.com/x,eu,\"com \"\"aspas\"\"\"\r\nsem senha,https://b.com,eu,\r\nso dominio,c.com,,123\r\n";
        let l = ler_csv(t);
        assert_eq!(l, [("a.com".to_string(), "eu".to_string(), "com \"aspas\"".to_string()), ("c.com".into(), String::new(), "123".into())]);
        // o CSV do app Senhas da Apple
        let apple = "Title,URL,Username,Password,Notes,OTPAuth\nx,https://d.com/,u,p,,\n";
        assert_eq!(ler_csv(apple), [("d.com".to_string(), "u".to_string(), "p".to_string())]);
        let mut v = Vec::new();
        assert_eq!(juntar_csv(&mut v, &l), 2);
        assert_eq!(juntar_csv(&mut v, &l), 0);
    }

    #[test]
    fn senha_gerada() {
        let a = gerar_senha().unwrap();
        assert_eq!(a.len(), 20);
        assert_eq!(a.split('-').map(str::len).collect::<Vec<_>>(), [6, 6, 6]);
        assert_eq!(a.chars().filter(char::is_ascii_uppercase).count(), 1);
        assert_eq!(a.chars().filter(char::is_ascii_digit).count(), 1);
        assert_ne!(a, gerar_senha().unwrap());
        assert!(!fraca(&a));
        for f in ["1234567", "password123", "aaaaaaaaaa", "20261223"] {
            assert!(fraca(f), "{f}");
        }
    }
}
