//! Rede do Finder: endereços de servidor (smb://servidor/pasta), a lista de compartilhamentos de um servidor
//! (\\servidor), os computadores da visão "Rede" da barra lateral e os servidores usados por último (Ctrl+K,
//! "Conectar ao Servidor", o Cmd+K do Mac). Só SMB, o compartilhamento de arquivos do Windows e do Mac.

use std::ffi::c_void;
use std::path::PathBuf;

use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::NetworkManagement::NetManagement::NetApiBufferFree;
use comum::windows::Win32::NetworkManagement::WNet::*;
use comum::windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1};
use comum::windows::Win32::UI::Shell::*;
use comum::*;

use crate::base::Entry;
use crate::pasta::known_folder;

const MAX_RECENTES: usize = 10;

/// `smb://servidor/pasta`, `cifs://…`, `\\servidor\pasta` ou `//servidor/pasta` viram `\\servidor\pasta`. Um usuário
/// escrito no endereço (`smb://ana@servidor`) sai: a senha é pedida pelo Windows. None = não é um endereço de rede.
pub fn para_unc(t: &str) -> Option<String> {
    let t = t.trim();
    let resto = ["smb://", "cifs://", "\\\\", "//"].iter().find_map(|p| {
        let ini = t.get(..p.len())?;
        ini.eq_ignore_ascii_case(p).then(|| &t[p.len()..])
    })?;
    if resto.starts_with("?\\") || resto.starts_with(".\\") {
        return None; // caminho local longo (\\?\C:\…)
    }
    let resto = resto.replace('/', "\\");
    let mut partes: Vec<&str> = resto.split('\\').filter(|p| !p.is_empty()).collect();
    let servidor = partes.first()?.rsplit('@').next().unwrap_or("");
    if servidor.is_empty() || servidor.contains([':', '*', '?', '"', '<', '>', '|', ' ']) {
        return None;
    }
    partes[0] = servidor;
    Some(format!("\\\\{}", partes.join("\\")))
}

/// O que se digita no "Conectar ao Servidor": também aceita só o nome do servidor, como no Mac.
pub fn endereco(t: &str) -> Option<String> {
    let t = t.trim();
    if let Some(u) = para_unc(t) {
        return Some(u);
    }
    if t.contains("://") || t.contains(':') || t.starts_with('\\') || t.starts_with('/') {
        return None; // http://, ftp://, C:\…
    }
    para_unc(&format!("smb://{t}"))
}

/// `\\servidor` (sem pasta): o nome do servidor
pub fn servidor_de(p: &str) -> Option<&str> {
    let resto = p.strip_prefix("\\\\")?.trim_end_matches('\\');
    (!resto.is_empty() && !resto.contains('\\') && resto != "?" && resto != ".").then_some(resto)
}

/// um servidor ou um compartilhamento inteiro: não se apaga, renomeia nem recorta (iria a pasta compartilhada toda)
pub fn raiz_de_rede(p: &str) -> bool {
    if p.starts_with("\\\\?\\") || p.starts_with("\\\\.\\") {
        return false;
    }
    p.strip_prefix("\\\\").is_some_and(|r| r.split('\\').filter(|s| !s.is_empty()).count() <= 2)
}

/// os erros do Windows que pedem usuário e senha
pub fn precisa_senha(erro: u32) -> bool {
    // acesso negado, senha inválida, não autenticado, logon falhou, conta restrita
    [5, 86, 1244, 1326, 1327].contains(&erro)
}

/// A janela do Windows de usuário e senha para `recurso` (`\\servidor\pasta`). true = conectou.
pub fn autenticar(hwnd: HWND, recurso: &str) -> bool {
    let mut nome = wz(recurso);
    let nr = NETRESOURCEW { dwType: RESOURCETYPE_ANY, lpRemoteName: PWSTR(nome.as_mut_ptr()), ..Default::default() };
    unsafe { WNetAddConnection3W(hwnd, &nr, PCWSTR::null(), PCWSTR::null(), CONNECT_INTERACTIVE | CONNECT_PROMPT) == NO_ERROR }
}

/// As pastas compartilhadas de `servidor` (sem impressoras nem as administrativas, que terminam em $).
pub fn compartilhamentos(servidor: &str) -> std::result::Result<Vec<String>, u32> {
    let nome = wz(&format!("\\\\{servidor}"));
    let mut buf: *mut u8 = std::ptr::null_mut();
    let (mut lidos, mut total) = (0u32, 0u32);
    let r = unsafe { NetShareEnum(pc(&nome), 1, &mut buf, u32::MAX, &mut lidos, &mut total, None) };
    let mut nomes = Vec::new();
    if r == 0 && !buf.is_null() {
        let itens = unsafe { std::slice::from_raw_parts(buf as *const SHARE_INFO_1, lidos as usize) };
        for i in itens {
            // tipo 0 = disco; o bit alto marca os especiais
            if i.shi1_type.0 & 0x8000_00FF != 0 {
                continue;
            }
            let n = unsafe { i.shi1_netname.to_string() }.unwrap_or_default();
            if !n.is_empty() && !n.ends_with('$') {
                nomes.push(n);
            }
        }
    }
    if !buf.is_null() {
        unsafe {
            NetApiBufferFree(Some(buf as *const c_void));
        }
    }
    if r != 0 {
        return Err(r);
    }
    nomes.sort_by_key(|n| n.to_lowercase());
    Ok(nomes)
}

/// um item da visão: desenhado como unidade de rede
fn item(caminho: String, nome: String) -> Entry {
    Entry { path: caminho, label: nome.clone(), name: nome, dir: true, drive_type: 4, ..Default::default() }
}

/// O conteúdo de `\\servidor`: os compartilhamentos; `perguntar` = se o servidor negar, pede usuário e senha.
pub fn listar_servidor(hwnd: HWND, servidor: &str, perguntar: bool) -> std::result::Result<Vec<Entry>, u32> {
    let mut r = compartilhamentos(servidor);
    if let Err(e) = r {
        if perguntar && precisa_senha(e) && autenticar(hwnd, &format!("\\\\{servidor}\\IPC$")) {
            r = compartilhamentos(servidor);
        }
    }
    r.map(|v| v.into_iter().map(|n| item(format!("\\\\{servidor}\\{n}"), n)).collect())
}

/// Os computadores que o Windows vê na rede (a pasta "Rede" do Explorador) e os servidores usados por último.
/// Pode demorar alguns segundos: chamar fora da thread da janela. Precisa do COM iniciado.
pub fn computadores() -> Vec<Entry> {
    let mut v: Vec<Entry> = Vec::new();
    let mut juntar = |servidor: &str, nome: String| {
        if !v.iter().any(|e| servidor_de(&e.path).is_some_and(|s| s.eq_ignore_ascii_case(servidor))) {
            v.push(item(format!("\\\\{servidor}"), nome));
        }
    };
    unsafe {
        let pasta = SHGetKnownFolderItem::<_, IShellItem>(&FOLDERID_NetworkFolder, KF_FLAG_DEFAULT, None);
        if let Ok(en) = pasta.and_then(|p| p.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems)) {
            loop {
                let mut it = [None];
                if en.Next(&mut it, None).is_err() {
                    break;
                }
                let Some(it) = it[0].take() else { break };
                let texto = |sigdn| {
                    it.GetDisplayName(sigdn).ok().map(|p: PWSTR| {
                        let t = p.to_string().unwrap_or_default();
                        comum::windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const c_void));
                        t
                    })
                };
                let Some(caminho) = texto(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
                // computadores são \\nome; impressoras, TVs e outros aparelhos ficam de fora
                let Some(servidor) = servidor_de(&caminho) else { continue };
                let nome = texto(SIGDN_NORMALDISPLAY).unwrap_or_else(|| servidor.to_string());
                juntar(servidor, nome);
            }
        }
    }
    for s in recentes() {
        let Some(servidor) = s.strip_prefix("\\\\").and_then(|r| r.split('\\').next()) else { continue };
        juntar(servidor, servidor.to_string());
    }
    v
}

fn arquivo() -> PathBuf {
    let dir = PathBuf::from(known_folder(&FOLDERID_RoamingAppData)).join("Arquivos");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("servidores.txt")
}

/// os servidores usados por último, o mais recente primeiro (`\\servidor\pasta`)
pub fn recentes() -> Vec<String> {
    if crate::modo_foto() {
        return Vec::new();
    }
    app2d::read_lines(&arquivo()).into_iter().filter(|l| l.starts_with("\\\\")).take(MAX_RECENTES).collect()
}

pub fn lembrar(unc: &str) {
    if crate::modo_foto() {
        return;
    }
    let mut v = recentes();
    v.retain(|s| !s.eq_ignore_ascii_case(unc));
    v.insert(0, unc.to_string());
    v.truncate(MAX_RECENTES);
    app2d::write_lines(&arquivo(), &v);
}

/// como o endereço aparece no painel e nas sugestões
pub fn como_smb(unc: &str) -> String {
    format!("smb://{}", unc.trim_start_matches('\\').replace('\\', "/"))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn enderecos_viram_unc() {
        assert_eq!(para_unc("smb://nas/fotos").as_deref(), Some("\\\\nas\\fotos"));
        assert_eq!(para_unc("SMB://ana@nas/fotos/2026/").as_deref(), Some("\\\\nas\\fotos\\2026"));
        assert_eq!(para_unc("\\\\192.168.0.2").as_deref(), Some("\\\\192.168.0.2"));
        assert_eq!(para_unc("//nas/x").as_deref(), Some("\\\\nas\\x"));
        for n in ["C:\\Users", "\\\\?\\C:\\x", "smb://", "http://site", "nas"] {
            assert_eq!(para_unc(n), None, "{n}");
        }
        assert_eq!(endereco(" nas ").as_deref(), Some("\\\\nas"));
        assert_eq!(endereco("nas/fotos").as_deref(), Some("\\\\nas\\fotos"));
        assert_eq!(endereco("ftp://nas"), None);
        assert_eq!(como_smb("\\\\nas\\fotos"), "smb://nas/fotos");
    }

    #[test]
    fn raizes_de_rede() {
        assert_eq!(servidor_de("\\\\nas"), Some("nas"));
        assert_eq!(servidor_de("\\\\nas\\fotos"), None);
        assert!(raiz_de_rede("\\\\nas") && raiz_de_rede("\\\\nas\\fotos") && raiz_de_rede("\\\\nas\\fotos\\"));
        assert!(!raiz_de_rede("\\\\nas\\fotos\\a.jpg") && !raiz_de_rede("C:\\") && !raiz_de_rede("\\\\?\\C:\\x"));
    }
}
