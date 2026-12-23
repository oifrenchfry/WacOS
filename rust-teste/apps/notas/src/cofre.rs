//! As notas bloqueadas, como no Mac: uma senha só para as Notas; o corpo de cada nota bloqueada é gravado cifrado
//! (AES-256-GCM, chave tirada da senha por PBKDF2-SHA256) pelo CNG do Windows. O título continua à vista, como no
//! Mac. A senha não é gravada em lugar nenhum: senha.txt guarda o sal e uma prova cifrada com a chave.

use std::ffi::c_void;

use comum::windows::core::PCWSTR;
use comum::windows::Win32::Security::Cryptography::*;

const VOLTAS: u64 = 310_000;
const PROVA: &str = "WacOS Notas";

pub type Sal = [u8; 16];
pub type Chave = [u8; 32];

fn aleatorio(b: &mut [u8]) -> bool {
    unsafe { BCryptGenRandom(None, b, BCRYPT_USE_SYSTEM_PREFERRED_RNG).is_ok() }
}

pub fn novo_sal() -> Option<Sal> {
    let mut s = [0u8; 16];
    aleatorio(&mut s).then_some(s)
}

pub fn derivar(senha: &str, sal: &Sal) -> Option<Chave> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    let mut chave = [0u8; 32];
    unsafe {
        BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_SHA256_ALGORITHM, PCWSTR::null(), BCRYPT_ALG_HANDLE_HMAC_FLAG).ok().ok()?;
        let r = BCryptDeriveKeyPBKDF2(alg, Some(senha.as_bytes()), Some(sal), VOLTAS, &mut chave, 0);
        let _ = BCryptCloseAlgorithmProvider(alg, 0);
        r.ok().ok()?;
    }
    Some(chave)
}

/// AES-256-GCM: `cifrar` devolve o texto cifrado e preenche a marca; `decifrar` confere a marca
unsafe fn gcm(chave: &Chave, nonce: &[u8; 12], marca: &mut [u8; 16], entrada: &[u8], cifrar: bool) -> Option<Vec<u8>> {
    let mut alg = BCRYPT_ALG_HANDLE::default();
    BCryptOpenAlgorithmProvider(&mut alg, BCRYPT_AES_ALGORITHM, PCWSTR::null(), Default::default()).ok().ok()?;
    let r = (|| {
        let modo: Vec<u8> = BCRYPT_CHAIN_MODE_GCM.as_wide().iter().chain([0u16].iter()).flat_map(|c| c.to_le_bytes()).collect();
        BCryptSetProperty(BCRYPT_HANDLE(alg.0), BCRYPT_CHAINING_MODE, &modo, 0).ok().ok()?;
        let mut k = BCRYPT_KEY_HANDLE::default();
        BCryptGenerateSymmetricKey(alg, &mut k, None, chave, 0).ok().ok()?;
        let mut nonce = *nonce;
        let info = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
            dwInfoVersion: 1,
            pbNonce: nonce.as_mut_ptr(),
            cbNonce: nonce.len() as u32,
            pbTag: marca.as_mut_ptr(),
            cbTag: marca.len() as u32,
            ..Default::default()
        };
        let p = Some(&info as *const _ as *const c_void);
        let mut saida = vec![0u8; entrada.len()];
        let mut n = 0u32;
        let st = if cifrar {
            BCryptEncrypt(k, Some(entrada), p, None, Some(&mut saida), &mut n, Default::default())
        } else {
            BCryptDecrypt(k, Some(entrada), p, None, Some(&mut saida), &mut n, Default::default())
        };
        let _ = BCryptDestroyKey(k);
        st.ok().ok()?;
        saida.truncate(n as usize);
        Some(saida)
    })();
    let _ = BCryptCloseAlgorithmProvider(alg, 0);
    r
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
pub fn de_hex(s: &str) -> Option<Vec<u8>> {
    let s = s.trim().as_bytes();
    if s.len() % 2 != 0 {
        return None;
    }
    s.chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}

/// o texto cifrado em hexadecimal: nonce (12) + marca (16) + dados
pub fn cifrar(chave: &Chave, texto: &str) -> Option<String> {
    let mut nonce = [0u8; 12];
    if !aleatorio(&mut nonce) {
        return None;
    }
    let mut marca = [0u8; 16];
    let c = unsafe { gcm(chave, &nonce, &mut marca, texto.as_bytes(), true) }?;
    Some(format!("{}{}{}", hex(&nonce), hex(&marca), hex(&c)))
}

/// None com a chave errada ou o arquivo mexido
pub fn decifrar(chave: &Chave, dados: &str) -> Option<String> {
    let b = de_hex(dados)?;
    if b.len() < 28 {
        return None;
    }
    let nonce: [u8; 12] = b[..12].try_into().ok()?;
    let mut marca: [u8; 16] = b[12..28].try_into().ok()?;
    String::from_utf8(unsafe { gcm(chave, &nonce, &mut marca, &b[28..], false) }?).ok()
}

// ---- a senha das Notas
fn arquivo(pasta: &str) -> String {
    format!("{pasta}\\senha.txt")
}

pub fn senha_definida(pasta: &str) -> bool {
    std::path::Path::new(&arquivo(pasta)).exists()
}

pub fn definir_senha(pasta: &str, senha: &str) -> Option<(Sal, Chave)> {
    let sal = novo_sal()?;
    let chave = derivar(senha, &sal)?;
    let t = format!("sal={}\nprova={}\n", hex(&sal), cifrar(&chave, PROVA)?);
    let tmp = format!("{}.tmp", arquivo(pasta));
    std::fs::write(&tmp, t).ok()?;
    std::fs::rename(&tmp, arquivo(pasta)).ok()?;
    Some((sal, chave))
}

/// o sal e a chave, se a senha é a das Notas
pub fn conferir(pasta: &str, senha: &str) -> Option<(Sal, Chave)> {
    let t = std::fs::read_to_string(arquivo(pasta)).ok()?;
    let v = |k: &str| t.lines().find_map(|l| l.strip_prefix(k));
    let sal: Sal = de_hex(v("sal=")?)?.try_into().ok()?;
    let chave = derivar(senha, &sal)?;
    (decifrar(&chave, v("prova=")?)? == PROVA).then_some((sal, chave))
}
