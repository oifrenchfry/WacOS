//! O WebView2 do leitor. O livro é servido de uma pasta por um endereço que não existe na rede, com uma CSP que
//! bloqueia os scripts do livro e tudo de fora; só o leitor.js do app roda na página. PDFs abrem no visor do Edge.

use std::path::{Path, PathBuf};

use comum::app2d::{self, key_down};
use comum::windows::core::{Interface, PCWSTR, PWSTR};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::Shell::SHCreateMemStream;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;

use crate::epub;

/// .invalid nunca existe na rede (RFC 2606): tudo daqui é respondido pelo app
pub const HOST: &str = "https://livro.wacos.invalid/";
const LEITOR_JS: &str = include_str!("leitor.js");
const CSP: &str = "default-src 'none'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; font-src 'self' data:; media-src 'self'; script-src 'none'; object-src 'none'; frame-src 'none'; form-action 'none'; base-uri 'none'";

/// o que a página avisa ao app
pub const AVISO_PAGINA: usize = 1;
pub const AVISO_PROXIMO: usize = 2;
pub const AVISO_ANTERIOR: usize = 3;
pub const AVISO_CARREGOU: usize = 4;
pub const AVISO_PRONTO: usize = 5;
pub const AVISO_FALHOU: usize = 6;
pub const AVISO_SAIR: usize = 7;
pub const AVISO_LINK: usize = 8;

thread_local! {
    static PASTA: std::cell::RefCell<PathBuf> = const { std::cell::RefCell::new(PathBuf::new()) };
    static W: std::cell::RefCell<Option<(ICoreWebView2Controller, ICoreWebView2)>> = const { std::cell::RefCell::new(None) };
}

fn com_web<T>(f: impl FnOnce(&ICoreWebView2Controller, &ICoreWebView2) -> T) -> Option<T> {
    let w = W.with(|w| w.borrow().clone())?;
    Some(f(&w.0, &w.1))
}

/// a pasta do livro aberto: só o que está nela é servido
pub fn pasta(p: &Path) {
    PASTA.with(|x| *x.borrow_mut() = p.to_path_buf());
}

fn tipo_de(nome: &str) -> &'static str {
    match nome.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "xhtml" | "xht" => "application/xhtml+xml",
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// o arquivo pedido por um endereço do livro
fn arquivo_de(url: &str) -> Option<(PathBuf, &'static str)> {
    let resto = url.strip_prefix(HOST)?;
    let resto = resto.split(['?', '#']).next()?;
    let caminho = epub::decodificar(resto);
    if !epub::caminho_ok(&caminho) {
        return None;
    }
    Some((PASTA.with(|p| p.borrow().join(&caminho)), tipo_de(&caminho)))
}

fn texto_de(f: impl FnOnce(&mut PWSTR) -> comum::windows::core::Result<()>) -> String {
    let mut u = PWSTR::null();
    if f(&mut u).is_err() {
        return String::new();
    }
    take_pwstr(u)
}

/// cria o WebView2 (invisível) dentro de `h`; o fim chega como AVISO_PRONTO ou AVISO_FALHOU
pub fn criar(h: HWND, dados: &Path, avisar: fn(usize, String)) {
    let _ = std::fs::create_dir_all(dados);
    let dados = wz(&dados.to_string_lossy());
    let hw = h.0 as isize;
    let pronto = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |res, env| {
        let Some(env) = env.filter(|_| res.is_ok()) else {
            avisar(AVISO_FALHOU, String::new());
            return Ok(());
        };
        let env2 = env.clone();
        let feito = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, c| {
            let ok = c.filter(|_| res.is_ok()).and_then(|c| unsafe { montar(&env2, c, avisar).ok() });
            avisar(if ok.is_some() { AVISO_PRONTO } else { AVISO_FALHOU }, String::new());
            Ok(())
        }));
        unsafe { env.CreateCoreWebView2Controller(HWND(hw as *mut _), &feito) }
    }));
    let r = unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), pc(&dados), None, &pronto) };
    if r.is_err() {
        avisar(AVISO_FALHOU, String::new());
    }
}

unsafe fn montar(env: &ICoreWebView2Environment, c: ICoreWebView2Controller, avisar: fn(usize, String)) -> comum::windows::core::Result<()> {
    let _ = c.SetIsVisible(false);
    let w = c.CoreWebView2()?;
    if let Ok(s) = w.Settings() {
        let _ = s.SetAreDevToolsEnabled(tem_arg("--devtools"));
        let _ = s.SetIsStatusBarEnabled(false);
        let _ = s.SetIsZoomControlEnabled(false);
        let _ = s.SetAreDefaultContextMenusEnabled(false);
        if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
            let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
        }
    }
    let filtro = wz(&format!("{HOST}*"));
    w.AddWebResourceRequestedFilter(pc(&filtro), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL)?;
    let mut tok = Default::default();
    let env = env.clone();
    w.add_WebResourceRequested(
        &WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let url = texto_de(|p| unsafe { args.Request()?.Uri(p) });
            let achado = arquivo_de(&url).and_then(|(p, t)| Some((std::fs::read(p).ok()?, t)));
            let (corpo, codigo, frase, cab) = match achado {
                Some((b, t)) => (Some(b), 200, "OK", format!("Content-Type: {t}\r\nContent-Security-Policy: {CSP}\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store")),
                None => (None, 404, "Not Found", String::new()),
            };
            unsafe {
                let fluxo = corpo.and_then(|b| SHCreateMemStream(Some(&b)));
                let (f, c) = (wz(frase), wz(&cab));
                let resp = env.CreateWebResourceResponse(fluxo.as_ref(), codigo, pc(&f), pc(&c))?;
                args.SetResponse(&resp)?;
            }
            Ok(())
        })),
        &mut tok,
    )?;
    // só o livro (ou o PDF aberto) navega; um link para a rede, clicado, abre no navegador
    w.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let url = texto_de(|u| unsafe { args.Uri(u) });
            if url.starts_with(HOST) {
                avisar(AVISO_LINK, url);
            } else if !(url.starts_with("file:///") && url.to_ascii_lowercase().ends_with(".pdf")) && url != "about:blank" {
                let mut clicado = BOOL(0);
                unsafe {
                    let _ = args.IsUserInitiated(&mut clicado);
                    let _ = args.SetCancel(true);
                }
                if clicado.as_bool() && (url.starts_with("https://") || url.starts_with("http://")) {
                    shell_open(&url, None);
                }
            }
            Ok(())
        })),
        &mut tok,
    )?;
    w.add_NewWindowRequested(
        &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let url = texto_de(|u| unsafe { args.Uri(u) });
            let mut clicado = BOOL(0);
            unsafe {
                let _ = args.IsUserInitiated(&mut clicado);
                args.SetHandled(true)?;
            }
            if clicado.as_bool() && (url.starts_with("https://") || url.starts_with("http://")) {
                shell_open(&url, None);
            }
            Ok(())
        })),
        &mut tok,
    )?;
    w.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
            avisar(AVISO_CARREGOU, String::new());
            Ok(())
        })),
        &mut tok,
    )?;
    w.add_WebMessageReceived(
        &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            if !texto_de(|p| unsafe { args.Source(p) }).starts_with(HOST) {
                return Ok(());
            }
            let m = texto_de(|p| unsafe { args.TryGetWebMessageAsString(p) });
            match m.as_str() {
                "prox" => avisar(AVISO_PROXIMO, String::new()),
                "ant" => avisar(AVISO_ANTERIOR, String::new()),
                m if m.starts_with("p ") && m.len() < 40 => avisar(AVISO_PAGINA, m[2..].to_string()),
                _ => {}
            }
            Ok(())
        })),
        &mut tok,
    )?;
    c.add_AcceleratorKeyPressed(
        &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut vk = 0u32;
            unsafe {
                let _ = args.KeyEventKind(&mut kind);
                let _ = args.VirtualKey(&mut vk);
            }
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                return Ok(());
            }
            let ctrl = key_down(VK_CONTROL.0) && !key_down(VK_MENU.0);
            // Esc e os atalhos do app com Ctrl (W, +, -, 0, O) vão para a janela
            if vk == VK_ESCAPE.0 as u32 {
                avisar(AVISO_SAIR, String::new());
            } else if ctrl && [b'W' as u32, b'O' as u32, b'0' as u32, 0xBB, 0xBD, 0x6B, 0x6D].contains(&vk) {
                unsafe {
                    let _ = args.SetHandled(true);
                    let _ = PostMessageW(app2d::wnd(), WM_KEYDOWN, WPARAM(vk as usize), LPARAM(0));
                }
            }
            Ok(())
        })),
        &mut tok,
    )?;
    W.with(|x| *x.borrow_mut() = Some((c, w)));
    Ok(())
}

pub fn navegar(url: &str) {
    com_web(|_, w| {
        let u = wz(url);
        unsafe {
            let _ = w.Navigate(pc(&u));
        }
    });
}

pub fn mostrar(visivel: bool) {
    com_web(|c, _| unsafe {
        let _ = c.SetIsVisible(visivel);
        if visivel {
            let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
    });
}

pub fn lugar(r: RECT) {
    com_web(|c, _| unsafe {
        let _ = c.SetBounds(r);
    });
}

pub fn moveu() {
    com_web(|c, _| unsafe {
        let _ = c.NotifyParentWindowPositionChanged();
    });
}

pub fn fundo(k: (u8, u8, u8)) {
    com_web(|c, _| {
        if let Ok(c2) = c.cast::<ICoreWebView2Controller2>() {
            unsafe {
                let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: k.0, G: k.1, B: k.2 });
            }
        }
    });
}

fn rodar(js: &str) {
    com_web(|_, w| {
        let j = wz(js);
        unsafe {
            let _ = w.ExecuteScript(pc(&j), &ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(()))));
        }
    });
}

/// põe o capítulo em páginas (`cfg` é um objeto JavaScript)
pub fn montar_paginas(cfg: &str) {
    rodar(&format!("if(!window.__wacosMontar){{{LEITOR_JS}}}\nif(document.body)window.__wacosMontar({cfg});"));
}
pub fn proxima() {
    rodar("window.__wacos&&window.__wacos.prox()");
}
pub fn anterior() {
    rodar("window.__wacos&&window.__wacos.ant()");
}

pub fn fechar() {
    if let Some((c, _)) = W.with(|w| w.borrow_mut().take()) {
        unsafe {
            let _ = c.Close();
        }
    }
}
