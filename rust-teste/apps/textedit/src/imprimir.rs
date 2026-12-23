//! Imprimir (Ctrl+P): a folha Imprimir do Mac (o Shell a mostra num processo à parte, como no Pré-Visualização) e as
//! páginas desenhadas pelo próprio RichEdit (EM_FORMATRANGE), com 2,54 cm de margem. Imprime uma cópia do documento num
//! RichEdit escondido: no tema escuro o texto claro da tela sai preto no papel, sem mexer no documento aberto.

use super::*;
use comum::impressao::{self, Opcoes};
use comum::windows::Win32::Graphics::Gdi::*;
use comum::windows::Win32::Storage::Xps::*;

pub const WM_TE_FOLHA: u32 = WM_APP + 0x21;
/// margem da folha em twips (1 polegada)
const MARGEM: i32 = 1440;

/// (área do texto, folha inteira) em twips, a partir do canto da área imprimível do DC
fn folha(dc: HDC) -> (RECT, RECT) {
    unsafe {
        let (dx, dy) = (GetDeviceCaps(dc, LOGPIXELSX).max(1), GetDeviceCaps(dc, LOGPIXELSY).max(1));
        let (mut w_, mut h) = (GetDeviceCaps(dc, PHYSICALWIDTH), GetDeviceCaps(dc, PHYSICALHEIGHT));
        if w_ <= 0 || h <= 0 {
            (w_, h) = (GetDeviceCaps(dc, HORZRES), GetDeviceCaps(dc, VERTRES));
        }
        let (ox, oy) = (GetDeviceCaps(dc, PHYSICALOFFSETX).max(0), GetDeviceCaps(dc, PHYSICALOFFSETY).max(0));
        let tx = |v: i32, d: i32| (v as i64 * 1440 / d as i64) as i32;
        let pagina = RECT { left: 0, top: 0, right: tx(w_, dx), bottom: tx(h, dy) };
        let m = MARGEM.min(pagina.right / 8);
        let texto = RECT { left: m - tx(ox, dx), top: m - tx(oy, dy), right: pagina.right - m - tx(ox, dx), bottom: pagina.bottom - m - tx(oy, dy) };
        (texto, pagina)
    }
}
/// desenha (ou só mede) a partir de `de`; devolve onde começa a página seguinte
fn formata(edit: HWND, dc: HDC, faixa: CHARRANGE, desenha: bool) -> i32 {
    let (rc, pagina) = folha(dc);
    let fr = FORMATRANGE { hdc: dc, hdcTarget: dc, rc, rcPage: pagina, chrg: faixa };
    unsafe { SendMessageW(edit, EM_FORMATRANGE, WPARAM(desenha as usize), LPARAM(&fr as *const _ as isize)).0 as i32 }
}
fn solta_cache(edit: HWND) {
    unsafe {
        let _ = SendMessageW(edit, EM_FORMATRANGE, WPARAM(0), LPARAM(0));
    }
}
/// onde começa e termina cada página
pub fn paginar(edit: HWND, dc: HDC) -> Vec<CHARRANGE> {
    let total = localizar::tamanho(edit);
    let mut v = Vec::new();
    let mut de = 0;
    loop {
        let prox = formata(edit, dc, CHARRANGE { cpMin: de, cpMax: -1 }, false);
        let fim = if prox <= de { total } else { prox.min(total) };
        v.push(CHARRANGE { cpMin: de, cpMax: fim });
        if fim >= total || v.len() >= 5000 {
            break;
        }
        de = fim;
    }
    solta_cache(edit);
    v
}

/// no RTF salvo no tema escuro, o texto padrão é quase branco: troca essa cor da tabela pela do tema claro
fn para_o_papel(rtf: Vec<u8>) -> Vec<u8> {
    const CLARA: &[u8] = b"\\red235\\green235\\blue235";
    const ESCURA: &[u8] = b"\\red20\\green20\\blue20";
    let mut s = Vec::with_capacity(rtf.len());
    let mut i = 0;
    while i < rtf.len() {
        if rtf[i..].starts_with(CLARA) {
            s.extend_from_slice(ESCURA);
            i += CLARA.len();
        } else {
            s.push(rtf[i]);
            i += 1;
        }
    }
    s
}

struct Leitura {
    dados: Vec<u8>,
    pos: usize,
}
unsafe extern "system" fn junta(c: usize, buf: *mut u8, n: i32, got: *mut i32) -> u32 {
    let v = &mut *(c as *mut Vec<u8>);
    v.extend_from_slice(std::slice::from_raw_parts(buf, n.max(0) as usize));
    *got = n;
    0
}
unsafe extern "system" fn entrega(c: usize, buf: *mut u8, n: i32, got: *mut i32) -> u32 {
    let l = &mut *(c as *mut Leitura);
    let k = (l.dados.len() - l.pos).min(n.max(0) as usize);
    std::ptr::copy_nonoverlapping(l.dados[l.pos..].as_ptr(), buf, k);
    l.pos += k;
    *got = k as i32;
    0
}
/// o documento num RichEdit escondido, nas cores do papel
fn copia_para_papel() -> Option<HWND> {
    let plain = a().plain;
    let formato = if plain { SF_TEXT | SF_UNICODE } else { SF_RTF };
    let mut dados: Vec<u8> = Vec::new();
    let mut es = EDITSTREAM { dwCookie: &mut dados as *mut _ as usize, dwError: 0, pfnCallback: Some(junta) };
    send(EM_STREAMOUT, formato as usize, &mut es as *mut _ as isize);
    if es.dwError != 0 {
        return None;
    }
    if !plain && dark() {
        dados = para_o_papel(dados);
    }
    unsafe {
        let inst = GetModuleHandleW(None).unwrap_or_default();
        let st = WS_CHILD | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL) as u32);
        let e = CreateWindowExW(WINDOW_EX_STYLE(0), MSFTEDIT_CLASS, w!(""), st, 0, 0, 100, 100, wnd(), None, inst, None).ok()?;
        let envia = |m: u32, w_: usize, l: isize| SendMessageW(e, m, WPARAM(w_), LPARAM(l)).0;
        envia(EM_SETTEXTMODE, if plain { TM_PLAINTEXT.0 } else { TM_RICHTEXT.0 } as usize, 0);
        envia(EM_EXLIMITTEXT, 0, 0x7FFFFFFE);
        envia(EM_SETTYPOGRAPHYOPTIONS, TO_ADVANCEDTYPOGRAPHY as usize, TO_ADVANCEDTYPOGRAPHY as isize);
        let mut l = Leitura { dados, pos: 0 };
        let mut es = EDITSTREAM { dwCookie: &mut l as *mut _ as usize, dwError: 0, pfnCallback: Some(entrega) };
        envia(EM_STREAMIN, formato as usize, &mut es as *mut _ as isize);
        if es.dwError != 0 {
            let _ = DestroyWindow(e);
            return None;
        }
        if plain {
            // texto simples: a letra da tela, em preto
            let mut cf = cur_char();
            cf.Base.dwMask = CFM_FACE | CFM_SIZE | CFM_COLOR;
            cf.Base.dwEffects = CFE_EFFECTS(0);
            cf.Base.crTextColor = colorref(0, 0, 0);
            envia(EM_SETCHARFORMAT, SCF_ALL as usize, &mut cf as *mut _ as isize);
        }
        Some(e)
    }
}
fn nome() -> String {
    if a().path.is_empty() {
        tr("Sem Título")
    } else {
        nome_arquivo(&a().path)
    }
}
fn falhou() {
    message_box(&tr("Não foi possível imprimir."), "TextEdit", MB_OK | MB_ICONERROR);
}
/// abre a folha; a impressão vem quando ela fechar (WM_TE_FOLHA)
pub fn pedir() {
    if !a().papel.0.is_null() {
        return; // a folha já está aberta
    }
    let (lista, padrao) = impressao::impressoras();
    let impressora = if padrao.is_empty() { lista.first().cloned().unwrap_or_default() } else { padrao };
    if impressora.is_empty() {
        message_box(&tr("Nenhuma impressora."), "TextEdit", MB_OK | MB_ICONERROR);
        return;
    }
    let Some(papel) = copia_para_papel() else { return falhou() };
    // a folha pergunta o número de páginas: contado na impressora padrão
    let Some(dc) = impressao::cria_dc(&Opcoes { impressora, copias: 1, ..Default::default() }) else {
        unsafe {
            let _ = DestroyWindow(papel);
        }
        return falhou();
    };
    let paginas = paginar(papel, dc).len();
    unsafe {
        let _ = DeleteDC(dc);
    }
    a().papel = papel;
    let janela = wnd().0 as isize;
    let nome = nome();
    std::thread::spawn(move || {
        let saida = std::env::temp_dir().join(format!("wacos-imprimir-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&saida);
        let shell = std::env::current_exe().map(|e| e.with_file_name(comum::nomes::EXE_SHELL)).unwrap_or_default();
        let st = std::process::Command::new(&shell).arg(format!("--folha-imprimir={}", saida.display())).arg(format!("--paginas={paginas}")).arg(format!("--nome={nome}")).status();
        let linha = std::fs::read_to_string(&saida).unwrap_or_default();
        let _ = std::fs::remove_file(&saida);
        let abriu = st.is_ok_and(|s| s.success());
        let resposta = Box::into_raw(Box::new((abriu, Opcoes::de_linha(&linha))));
        unsafe {
            if PostMessageW(HWND(janela as *mut _), WM_TE_FOLHA, WPARAM(0), LPARAM(resposta as isize)).is_err() {
                drop(Box::from_raw(resposta));
            }
        }
    });
}
/// a folha fechou: imprime (ou nada, se cancelaram) e solta a cópia
pub fn folha_fechou(l: LPARAM) {
    let (abriu, opcoes) = *unsafe { Box::from_raw(l.0 as *mut (bool, Option<Opcoes>)) };
    let papel = std::mem::take(&mut a().papel);
    if !abriu {
        falhou();
    } else if let Some(o) = opcoes {
        if !enviar(papel, &o) {
            falhou();
        }
    }
    unsafe {
        let _ = DestroyWindow(papel);
    }
}
fn enviar(papel: HWND, o: &Opcoes) -> bool {
    let Some(dc) = impressao::cria_dc(o) else { return false };
    let paginas = paginar(papel, dc);
    let nome = wz(&nome());
    let ok = unsafe {
        let di = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: pc(&nome), ..Default::default() };
        if StartDocW(dc, &di) > 0 {
            for i in impressao::paginas(&o.paginas, paginas.len() as u32) {
                StartPage(dc);
                formata(papel, dc, paginas[i as usize], true);
                EndPage(dc);
            }
            solta_cache(papel);
            EndDoc(dc) > 0
        } else {
            false
        }
    };
    unsafe {
        let _ = DeleteDC(dc);
    }
    ok
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn cor_clara_vira_escura_no_papel() {
        let rtf = br"{\colortbl ;\red235\green235\blue235;\red255\green59\blue48;}".to_vec();
        assert_eq!(para_o_papel(rtf), br"{\colortbl ;\red20\green20\blue20;\red255\green59\blue48;}".to_vec());
    }

    #[test]
    fn documento_longo_tem_varias_paginas_sem_buracos() {
        let texto = "linha de teste para a impressão\r\n".repeat(600);
        let e = localizar::testes::editor(&texto);
        let dc = unsafe { CreateCompatibleDC(None) };
        let p = paginar(e, dc);
        assert!(p.len() > 1, "{} páginas", p.len());
        assert_eq!({ p[0].cpMin }, 0);
        for par in p.windows(2) {
            assert_eq!({ par[0].cpMax }, { par[1].cpMin });
        }
        assert_eq!({ p[p.len() - 1].cpMax }, localizar::tamanho(e));
        // um documento vazio ainda é uma folha
        assert_eq!(paginar(localizar::testes::editor(""), dc).len(), 1);
        unsafe {
            let _ = DeleteDC(dc);
        }
    }
}
