//! As famílias instaladas (DirectWrite), e instalar/remover fontes só do usuário (%LOCALAPPDATA%\Microsoft\Windows\
//! Fonts e HKCU, como o "Instalar" do Windows; sem administrador).

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use comum::app2d::{dw, read_lines, write_lines};
use comum::windows::core::*;
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::Graphics::Gdi::{AddFontResourceW, RemoveFontResourceW};
use comum::windows::Win32::System::Registry::*;
use comum::windows::Win32::UI::Shell::*;
use comum::windows::Win32::UI::WindowsAndMessaging::{SendNotifyMessageW, HWND_BROADCAST, WM_FONTCHANGE};
use comum::*;

const CHAVE: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion\\Fonts");

#[derive(Clone)]
pub struct Face {
    pub estilo: String,
    pub peso: DWRITE_FONT_WEIGHT,
    pub inclinacao: DWRITE_FONT_STYLE,
    pub largura: DWRITE_FONT_STRETCH,
    pub arquivo: String,
    pub completo: String,
    pub postscript: String,
    pub versao: String,
    pub direitos: String,
    pub desenho: String,
}

#[derive(Clone)]
pub struct Familia {
    pub nome: String,
    pub faces: Vec<Face>,
    pub mono: bool,
    /// instalada só para este usuário (dá para remover)
    pub usuario: bool,
}

pub fn pasta_usuario() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Microsoft").join("Windows").join("Fonts")
}

pub fn do_usuario(arquivo: &str) -> bool {
    !arquivo.is_empty() && arquivo.to_lowercase().starts_with(&(pasta_usuario().to_string_lossy().to_lowercase() + "\\"))
}

unsafe fn nome_local(s: &IDWriteLocalizedStrings) -> String {
    let (mut i, mut ha) = (0u32, BOOL(0));
    let _ = s.FindLocaleName(w!("en-us"), &mut i, &mut ha);
    if !ha.as_bool() {
        i = 0;
    }
    let Ok(n) = s.GetStringLength(i) else { return String::new() };
    let mut b = vec![0u16; n as usize + 1];
    if s.GetString(i, &mut b).is_err() {
        return String::new();
    }
    from_w(&b)
}

unsafe fn informacao(f: &IDWriteFont, qual: DWRITE_INFORMATIONAL_STRING_ID) -> String {
    let mut s: Option<IDWriteLocalizedStrings> = None;
    let mut ha = BOOL(0);
    if f.GetInformationalStrings(qual, &mut s, &mut ha).is_err() || !ha.as_bool() {
        return String::new();
    }
    s.map(|s| nome_local(&s)).unwrap_or_default()
}

unsafe fn arquivo_da_face(f: &IDWriteFont) -> Option<String> {
    let face = f.CreateFontFace().ok()?;
    let mut n = 0u32;
    face.GetFiles(&mut n, None).ok()?;
    if n == 0 {
        return None;
    }
    let mut v: Vec<Option<IDWriteFontFile>> = vec![None; n as usize];
    face.GetFiles(&mut n, Some(v.as_mut_ptr())).ok()?;
    let arq = v.into_iter().next().flatten()?;
    let mut chave: *mut c_void = std::ptr::null_mut();
    let mut tam = 0u32;
    arq.GetReferenceKey(&mut chave, &mut tam).ok()?;
    let local: IDWriteLocalFontFileLoader = arq.GetLoader().ok()?.cast().ok()?;
    let len = local.GetFilePathLengthFromKey(chave, tam).ok()?;
    let mut b = vec![0u16; len as usize + 1];
    local.GetFilePathFromKey(chave, tam, &mut b).ok()?;
    Some(from_w(&b))
}

/// as famílias instaladas, em ordem alfabética
pub fn familias() -> Vec<Familia> {
    let mut out = Vec::new();
    unsafe {
        let mut col: Option<IDWriteFontCollection> = None;
        if dw().GetSystemFontCollection(&mut col, true).is_err() {
            return out;
        }
        let Some(col) = col else { return out };
        for i in 0..col.GetFontFamilyCount() {
            let Ok(fam) = col.GetFontFamily(i) else { continue };
            let Ok(nomes) = fam.GetFamilyNames() else { continue };
            let nome = nome_local(&nomes);
            if nome.is_empty() {
                continue;
            }
            let mut f = Familia { nome, faces: Vec::new(), mono: false, usuario: false };
            for j in 0..fam.GetFontCount() {
                let Ok(font) = fam.GetFont(j) else { continue };
                // negrito e itálico "falsos" do DirectWrite não são faces instaladas
                if font.GetSimulations() != DWRITE_FONT_SIMULATIONS_NONE {
                    continue;
                }
                let estilo = font.GetFaceNames().map(|n| nome_local(&n)).unwrap_or_default();
                if let Ok(f1) = font.cast::<IDWriteFont1>() {
                    f.mono |= f1.IsMonospacedFont().as_bool();
                }
                let arquivo = arquivo_da_face(&font).unwrap_or_default();
                f.usuario |= do_usuario(&arquivo);
                f.faces.push(Face {
                    estilo,
                    peso: font.GetWeight(),
                    inclinacao: font.GetStyle(),
                    largura: font.GetStretch(),
                    arquivo,
                    completo: informacao(&font, DWRITE_INFORMATIONAL_STRING_FULL_NAME),
                    postscript: informacao(&font, DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME),
                    versao: informacao(&font, DWRITE_INFORMATIONAL_STRING_VERSION_STRINGS),
                    direitos: informacao(&font, DWRITE_INFORMATIONAL_STRING_COPYRIGHT_NOTICE),
                    desenho: informacao(&font, DWRITE_INFORMATIONAL_STRING_DESIGNER),
                });
            }
            if !f.faces.is_empty() {
                out.push(f);
            }
        }
    }
    out.sort_by_key(|f| f.nome.to_lowercase());
    out
}

/// (nome para o registro) se o arquivo é uma fonte que o Windows entende
fn conferir(p: &Path) -> Option<String> {
    unsafe {
        let w_ = wz(&p.to_string_lossy());
        let arq = dw().CreateFontFileReference(pc(&w_), None).ok()?;
        let mut ok = BOOL(0);
        let mut tipo = DWRITE_FONT_FILE_TYPE_UNKNOWN;
        let mut face = DWRITE_FONT_FACE_TYPE_UNKNOWN;
        let mut n = 0u32;
        arq.Analyze(&mut ok, &mut tipo, Some(&mut face), &mut n).ok()?;
        if !ok.as_bool() || n == 0 {
            return None;
        }
        let truetype = !matches!(tipo, DWRITE_FONT_FILE_TYPE_CFF);
        let base = p.file_stem()?.to_string_lossy().into_owned();
        Some(format!("{base} ({})", if truetype { "TrueType" } else { "OpenType" }))
    }
}

fn avisar_mudanca() {
    unsafe {
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_FONTCHANGE, WPARAM(0), LPARAM(0));
    }
}

/// copia para a pasta de fontes do usuário e registra. Err: a mensagem para mostrar
pub fn instalar(origem: &Path) -> std::result::Result<(), String> {
    let ext = origem.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if !["ttf", "otf", "ttc", "otc"].contains(&ext.as_str()) || conferir(origem).is_none() {
        return Err(tr("Este arquivo não é uma fonte que o Windows entende."));
    }
    let falha = || tr("Não foi possível instalar a fonte.");
    let pasta = pasta_usuario();
    std::fs::create_dir_all(&pasta).map_err(|_| falha())?;
    let nome = origem.file_name().ok_or_else(falha)?;
    let destino = pasta.join(nome);
    if destino.exists() {
        let iguais = std::fs::read(origem).ok().zip(std::fs::read(&destino).ok()).is_some_and(|(x, y)| x == y);
        if !iguais {
            return Err(tr("Já existe outra fonte instalada com esse nome de arquivo."));
        }
    } else {
        std::fs::copy(origem, &destino).map_err(|_| falha())?;
    }
    let valor = conferir(&destino).ok_or_else(falha)?;
    let caminho = wz(&destino.to_string_lossy());
    unsafe {
        let v = wz(&valor);
        let r = RegSetKeyValueW(HKEY_CURRENT_USER, CHAVE, pc(&v), REG_SZ.0, Some(caminho.as_ptr() as *const c_void), (caminho.len() * 2) as u32);
        if r != ERROR_SUCCESS {
            return Err(falha());
        }
        AddFontResourceW(pc(&caminho));
    }
    // instalada de novo: deixa de constar como desativada
    let mut d = desativadas();
    let destino = destino.to_string_lossy();
    if d.iter().any(|x| x.arquivos.iter().any(|(_, p)| p.eq_ignore_ascii_case(&destino))) {
        for x in &mut d {
            x.arquivos.retain(|(_, p)| !p.eq_ignore_ascii_case(&destino));
        }
        guardar_desativadas(&d);
    }
    avisar_mudanca();
    Ok(())
}

/// os valores do HKCU que apontam para `arquivo`
fn valores_de(arquivo: &str) -> Vec<Vec<u16>> {
    let mut out = Vec::new();
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, CHAVE, 0, KEY_READ, &mut k) != ERROR_SUCCESS {
            return out;
        }
        for i in 0.. {
            let mut nome = [0u16; 512];
            let mut n = nome.len() as u32;
            let mut dados = [0u8; 2048];
            let mut tam = dados.len() as u32;
            let r = RegEnumValueW(k, i, PWSTR(nome.as_mut_ptr()), &mut n, None, None, Some(dados.as_mut_ptr()), Some(&mut tam));
            if r != ERROR_SUCCESS {
                break;
            }
            let v: Vec<u16> = dados[..tam as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            if from_w(&v).eq_ignore_ascii_case(arquivo) {
                let mut x = nome[..n as usize].to_vec();
                x.push(0);
                out.push(x);
            }
        }
        let _ = RegCloseKey(k);
    }
    out
}

/// Onde fica o arquivo de uma fonte removida enquanto o Windows o segura: o serviço de Cache de Fontes mantém
/// aberta toda fonte que já leu, e aí a Lixeira recusa o arquivo (mas renomear funciona)
fn pasta_removidas() -> PathBuf {
    pasta_usuario().with_file_name("FontsRemovidasWacOS")
}

fn para_lixeira(arquivo: &str) -> bool {
    let mut de: Vec<u16> = w(arquivo);
    de.extend([0, 0]);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(de.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    unsafe { SHFileOperationW(&mut op) == 0 && !Path::new(arquivo).exists() }
}

/// chamada ao abrir: tenta de novo mandar para a Lixeira o que ficou esperando
pub fn apagar_pendentes() {
    for e in std::fs::read_dir(pasta_removidas()).into_iter().flatten().flatten() {
        para_lixeira(&e.path().to_string_lossy());
    }
}

/// tira o arquivo da pasta de fontes sem apagar (o nome fica livre para instalar de novo)
fn guardar(arquivo: &str) -> bool {
    let pasta = pasta_removidas();
    let Some(nome) = Path::new(arquivo).file_name() else { return false };
    let _ = std::fs::create_dir_all(&pasta);
    let mut destino = pasta.join(nome);
    let mut n = 2;
    while destino.exists() {
        destino = pasta.join(format!("{n} {}", nome.to_string_lossy()));
        n += 1;
    }
    std::fs::rename(arquivo, destino).is_ok()
}

/// tira do registro e manda os arquivos (só os da pasta do usuário) para a Lixeira, na hora ou numa próxima
/// vez que o app abrir. false: a fonte não saiu
pub fn remover(f: &Familia) -> bool {
    let mut arquivos: Vec<String> = f.faces.iter().map(|x| x.arquivo.clone()).filter(|p| do_usuario(p)).collect();
    arquivos.sort();
    arquivos.dedup();
    let mut ok = !arquivos.is_empty();
    for p in arquivos {
        let caminho = wz(&p);
        unsafe {
            for v in valores_de(&p) {
                ok &= RegDeleteKeyValueW(HKEY_CURRENT_USER, CHAVE, pc(&v)) == ERROR_SUCCESS;
            }
            let _ = RemoveFontResourceW(pc(&caminho));
        }
        ok &= para_lixeira(&p) || guardar(&p);
    }
    avisar_mudanca();
    ok
}

/// o Windows ainda entende o arquivo
pub fn abre(p: &Path) -> bool {
    conferir(p).is_some()
}

// ---- desativadas: fora do registro (nenhum app as vê), mas o arquivo continua onde estava
const DESATIVADAS: &str = "fontes-desativadas.txt";

pub struct Desativada {
    pub familia: String,
    /// (nome do valor no registro, arquivo)
    pub arquivos: Vec<(String, String)>,
}

/// uma linha por arquivo: família, valor no registro, caminho
pub fn desativadas() -> Vec<Desativada> {
    let mut v: Vec<Desativada> = Vec::new();
    for l in read_lines(&data_path(DESATIVADAS)) {
        let p: Vec<&str> = l.split('\t').collect();
        if p.len() < 3 || !do_usuario(p[2]) || !Path::new(p[2]).exists() {
            continue;
        }
        let par = (p[1].to_string(), p[2].to_string());
        match v.iter_mut().find(|d| d.familia == p[0]) {
            Some(d) => d.arquivos.push(par),
            None => v.push(Desativada { familia: p[0].to_string(), arquivos: vec![par] }),
        }
    }
    v.sort_by_key(|d| d.familia.to_lowercase());
    v
}

fn guardar_desativadas(v: &[Desativada]) {
    let linhas: Vec<String> = v.iter().flat_map(|d| d.arquivos.iter().map(move |(n, p)| format!("{}\t{n}\t{p}", d.familia))).collect();
    write_lines(&data_path(DESATIVADAS), &linhas);
}

/// false: não saiu do registro
pub fn desativar(f: &Familia) -> bool {
    let mut arquivos: Vec<String> = f.faces.iter().map(|x| x.arquivo.clone()).filter(|p| do_usuario(p)).collect();
    arquivos.sort();
    arquivos.dedup();
    let mut ok = !arquivos.is_empty();
    let mut pares = Vec::new();
    for p in arquivos {
        let caminho = wz(&p);
        unsafe {
            for v in valores_de(&p) {
                pares.push((from_w(&v), p.clone()));
                ok &= RegDeleteKeyValueW(HKEY_CURRENT_USER, CHAVE, pc(&v)) == ERROR_SUCCESS;
            }
            let _ = RemoveFontResourceW(pc(&caminho));
        }
    }
    if !pares.is_empty() {
        let mut v = desativadas();
        v.retain(|d| d.familia != f.nome);
        v.push(Desativada { familia: f.nome.clone(), arquivos: pares });
        guardar_desativadas(&v);
    }
    avisar_mudanca();
    ok
}

pub fn ativar(familia: &str) -> bool {
    let mut v = desativadas();
    let Some(i) = v.iter().position(|d| d.familia == familia) else { return false };
    let mut ok = true;
    for (nome, p) in &v[i].arquivos {
        let caminho = wz(p);
        let n = wz(nome);
        unsafe {
            ok &= RegSetKeyValueW(HKEY_CURRENT_USER, CHAVE, pc(&n), REG_SZ.0, Some(caminho.as_ptr() as *const c_void), (caminho.len() * 2) as u32) == ERROR_SUCCESS;
            AddFontResourceW(pc(&caminho));
        }
    }
    if ok {
        v.remove(i);
        guardar_desativadas(&v);
    }
    avisar_mudanca();
    ok
}

/// apaga de vez uma fonte desativada
pub fn remover_desativada(familia: &str) -> bool {
    let mut v = desativadas();
    let Some(i) = v.iter().position(|d| d.familia == familia) else { return false };
    let mut ok = true;
    for (_, p) in &v[i].arquivos {
        ok &= para_lixeira(p) || guardar(p);
    }
    v.remove(i);
    guardar_desativadas(&v);
    ok
}

/// os caracteres que a face tem (do plano básico), para a grade de caracteres
pub fn caracteres(familia: &str, peso: DWRITE_FONT_WEIGHT, largura: DWRITE_FONT_STRETCH, inclinacao: DWRITE_FONT_STYLE) -> Vec<char> {
    let mut v = Vec::new();
    unsafe {
        let mut col: Option<IDWriteFontCollection> = None;
        if dw().GetSystemFontCollection(&mut col, false).is_err() {
            return v;
        }
        let Some(col) = col else { return v };
        let n = wz(familia);
        let (mut i, mut ha) = (0u32, BOOL(0));
        if col.FindFamilyName(pc(&n), &mut i, &mut ha).is_err() || !ha.as_bool() {
            return v;
        }
        let Ok(font) = col.GetFontFamily(i).and_then(|f| f.GetFirstMatchingFont(peso, largura, inclinacao)) else { return v };
        for c in 0x21u32..=0xFFFF {
            let Some(ch) = char::from_u32(c) else { continue };
            if !ch.is_control() && font.HasCharacter(c).is_ok_and(|b| b.as_bool()) {
                v.push(ch);
                if v.len() >= 3000 {
                    break;
                }
            }
        }
    }
    v
}
