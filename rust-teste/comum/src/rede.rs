//! GET por HTTPS com o WinHTTP (o mesmo que os apps em C++ usam: Relógio, Clima, Setup).

use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::*;

use crate::{pc, wz};

/// GET https://<host><path>; None se falhar. Limite de `max` bytes.
pub fn get(host: &str, path: &str, agente: &str, max: usize) -> Option<Vec<u8>> {
    unsafe {
        let ag = wz(agente);
        let ses = WinHttpOpen(pc(&ag), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if ses.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(ses, 5000, 5000, 8000, 8000);
        let h = wz(host);
        let con = WinHttpConnect(ses, pc(&h), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let mut body = Vec::new();
        let mut ok = false;
        if !con.is_null() {
            let verb = wz("GET");
            let p = wz(path);
            let req = WinHttpOpenRequest(con, pc(&verb), pc(&p), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
            if !req.is_null() {
                if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok() {
                    ok = true;
                    let mut avail = 0u32;
                    while WinHttpQueryDataAvailable(req, &mut avail).is_ok() && avail > 0 && body.len() < max {
                        let mut chunk = vec![0u8; avail as usize];
                        let mut got = 0u32;
                        if WinHttpReadData(req, chunk.as_mut_ptr() as *mut _, avail, &mut got).is_err() || got == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..got as usize]);
                    }
                }
                let _ = WinHttpCloseHandle(req);
            }
            let _ = WinHttpCloseHandle(con);
        }
        let _ = WinHttpCloseHandle(ses);
        ok.then_some(body)
    }
}

/// %XX de tudo que não é letra, número, - ou . (como os apps em C++)
pub fn url_encode(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// "chave":"valor" (a primeira ocorrência; JSON simples, como o JsonField do C++)
pub fn json_field(j: &str, chave: &str) -> String {
    let k = format!("\"{chave}\":\"");
    let Some(p) = j.find(&k) else { return String::new() };
    let p = p + k.len();
    j[p..].find('"').map(|e| j[p..p + e].to_string()).unwrap_or_default()
}

/// "chave":número (a primeira ocorrência a partir de `de`)
pub fn json_num(j: &str, chave: &str, de: usize) -> Option<f64> {
    let k = format!("\"{chave}\":");
    let p = j[de..].find(&k)? + de + k.len();
    let s = &j[p..];
    let fim = s.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == 'E' || c == '+')).unwrap_or(s.len());
    s[..fim].parse().ok()
}

/// (usa TLS, servidor, porta, caminho com a consulta) de um endereço http ou https
pub fn partes(url: &str) -> Option<(bool, String, u16, String)> {
    let (esquema, resto) = url.trim().split_once("://")?;
    let tls = match esquema.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return None,
    };
    let resto = resto.split('#').next()?;
    let fim = resto.find(['/', '?']).unwrap_or(resto.len());
    let (servidor, caminho) = resto.split_at(fim);
    // sem usuário:senha no endereço
    if servidor.is_empty() || servidor.contains(['@', '\\', ' ']) {
        return None;
    }
    let (host, porta) = match servidor.rsplit_once(':') {
        Some((h, p)) if !h.ends_with(']') && !h.contains(':') => (h, p.parse().ok()?),
        _ => (servidor, if tls { 443 } else { 80 }),
    };
    if host.is_empty() {
        return None;
    }
    // espaços e letras fora do ASCII em %XX; o resto fica como veio (o endereço já pode estar codificado)
    let mut p = String::new();
    if !caminho.starts_with('/') {
        p.push('/');
    }
    for b in caminho.bytes() {
        if b > 0x20 && b < 0x7F {
            p.push(b as char);
        } else {
            p.push_str(&format!("%{b:02X}"));
        }
    }
    Some((tls, host.to_string(), porta, p))
}

/// GET de um endereço qualquer (feeds e capas), seguindo redirecionamentos. None se falhar, se a resposta não for
/// 200 ou se passar de `max` bytes.
pub fn get_url(url: &str, agente: &str, max: usize) -> Option<Vec<u8>> {
    let (tls, host, porta, caminho) = partes(url)?;
    unsafe {
        let ag = wz(agente);
        let ses = WinHttpOpen(pc(&ag), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if ses.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(ses, 8000, 8000, 15000, 20000);
        let h = wz(&host);
        let con = WinHttpConnect(ses, pc(&h), porta, 0);
        let mut corpo = None;
        if !con.is_null() {
            let verbo = wz("GET");
            let p = wz(&caminho);
            let flags = if tls { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
            let req = WinHttpOpenRequest(con, pc(&verbo), pc(&p), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags);
            if !req.is_null() {
                // gzip: os feeds grandes encolhem muito
                let tudo = (WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE).to_ne_bytes();
                let _ = WinHttpSetOption(Some(req), WINHTTP_OPTION_DECOMPRESSION, Some(&tudo));
                if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok() {
                    let mut codigo = 0u32;
                    let mut n = 4u32;
                    let ok = WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut codigo as *mut _ as *mut _), &mut n, std::ptr::null_mut()).is_ok() && codigo == 200;
                    let mut body = Vec::new();
                    let mut inteiro = false;
                    while ok {
                        let mut avail = 0u32;
                        if WinHttpQueryDataAvailable(req, &mut avail).is_err() {
                            break;
                        }
                        if avail == 0 {
                            inteiro = true;
                            break;
                        }
                        if body.len() + avail as usize > max {
                            break;
                        }
                        let mut chunk = vec![0u8; avail as usize];
                        let mut got = 0u32;
                        if WinHttpReadData(req, chunk.as_mut_ptr() as *mut _, avail, &mut got).is_err() || got == 0 {
                            break;
                        }
                        body.extend_from_slice(&chunk[..got as usize]);
                    }
                    if inteiro {
                        corpo = Some(body);
                    }
                }
                let _ = WinHttpCloseHandle(req);
            }
            let _ = WinHttpCloseHandle(con);
        }
        let _ = WinHttpCloseHandle(ses);
        corpo
    }
}

#[cfg(test)]
mod testes {
    use super::partes;

    #[test]
    fn endereco_em_partes() {
        assert_eq!(partes("https://exemplo.com/feed.xml?a=1#x"), Some((true, "exemplo.com".into(), 443, "/feed.xml?a=1".into())));
        assert_eq!(partes("HTTP://exemplo.com:8080"), Some((false, "exemplo.com".into(), 8080, "/".into())));
        assert_eq!(partes("https://exemplo.com?x=1"), Some((true, "exemplo.com".into(), 443, "/?x=1".into())));
        assert_eq!(partes("https://exemplo.com/a b/ç"), Some((true, "exemplo.com".into(), 443, "/a%20b/%C3%A7".into())));
        for u in ["ftp://x/y", "file:///c:/x", "https://", "https://a@b.com/", "exemplo.com/feed", "https://x:porta/"] {
            assert_eq!(partes(u), None, "{u}");
        }
    }
}
