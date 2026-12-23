//! Os apps que são um site da Apple (iCloud.com e tv.apple.com) com a cara do Mac: uma barra unificada (Voltar, o
//! título, Recarregar) e o WebView2 embaixo. Todos usam o mesmo perfil (%LOCALAPPDATA%\WacOS\iCloud): entrar uma vez vale para todos, como a
//! conta Apple no Mac. O WacOS não vê a senha: quem pede e guarda a sessão é a página da Apple.
//!
//! - Um documento que o iCloud abre em "outra aba" vira outra janela do app (mesma sessão).
//! - Links para fora da Apple abrem no navegador padrão.
//! - Ctrl+W fecha a janela. O resto dos atalhos é o do iCloud.com.

use std::cell::RefCell;

use comum::app2d::{self, *};
use comum::windows::core::{Interface, PCWSTR, PWSTR};
use comum::windows::Win32::Foundation::*;
use comum::windows::Win32::Graphics::DirectWrite::*;
use comum::windows::Win32::System::LibraryLoader::GetModuleHandleW;
use comum::windows::Win32::UI::Input::KeyboardAndMouse::*;
use comum::windows::Win32::UI::WindowsAndMessaging::*;
use comum::*;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;

const BARRA: f32 = 52.0;
const CLASSE_DOC: &str = "WacOSiCloudDocumento";
const SEM_WEBVIEW2: &str = "Este app precisa do WebView2 Runtime da Microsoft. Instale-o em go.microsoft.com/fwlink/p/?LinkId=2124703 e abra o app de novo.";
const NAO_ABRIU: &str = "Não foi possível abrir o iCloud. Feche os outros apps do iCloud e tente de novo.";

#[derive(Clone, Copy)]
pub struct Site {
    pub classe: &'static str,
    pub nome: &'static str,
    pub url: &'static str,
}

struct App {
    site: Site,
    env: Option<ICoreWebView2Environment>,
    principal: isize,
    controller: Option<ICoreWebView2Controller>,
    web: Option<ICoreWebView2>,
    titulo: String,
    pode_voltar: bool,
    carregou: bool,
    erro: String,
    tf: Option<IDWriteTextFormat>,
    tf_centro: Option<IDWriteTextFormat>,
    hits: Vec<(u8, RectF)>,
    /// as janelas de documento abertas
    documentos: Vec<(isize, ICoreWebView2Controller)>,
    principal_aberta: bool,
}

thread_local! {
    static A: RefCell<Option<App>> = const { RefCell::new(None) };
}
/// o estado, num empréstimo curto (as chamadas ao WebView2 podem voltar para dentro do app)
fn com<T>(f: impl FnOnce(&mut App) -> T) -> T {
    A.with(|a| f(a.borrow_mut().as_mut().expect("app")))
}

/// o endereço é da Apple (só https; about:, data: e blob: são da própria página)
pub fn da_apple(url: &str) -> bool {
    const DOMINIOS: [&str; 6] = ["icloud.com", "apple.com", "apple-cloudkit.com", "icloud-content.com", "cdn-apple.com", "icloud.com.cn"];
    let u = url.to_ascii_lowercase();
    if u.starts_with("about:") || u.starts_with("data:") || u.starts_with("blob:") {
        return true;
    }
    let Some(resto) = u.strip_prefix("https://") else { return false };
    let host = resto.split(['/', '\\', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    DOMINIOS.iter().any(|d| host == *d || host.strip_suffix(d).is_some_and(|s| s.ends_with('.')))
}

fn abrir_fora(url: &str) {
    let u = url.to_ascii_lowercase();
    if u.starts_with("https://") || u.starts_with("http://") || u.starts_with("mailto:") {
        shell_open(url, None);
    }
}

fn texto_de(f: impl FnOnce(&mut PWSTR) -> comum::windows::core::Result<()>) -> String {
    let mut u = PWSTR::null();
    if f(&mut u).is_err() {
        return String::new();
    }
    take_pwstr(u)
}

fn tema(w: &ICoreWebView2) {
    unsafe {
        if let Ok(p) = w.cast::<ICoreWebView2_13>().and_then(|w13| w13.Profile()) {
            let _ = p.SetPreferredColorScheme(if dark() { COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK } else { COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT });
        }
    }
}

/// o WebView2 da janela principal fica embaixo da barra
fn ajustar() {
    let Some((c, h)) = com(|a| a.controller.clone().map(|c| (c, a.principal))) else { return };
    let h = HWND(h as *mut _);
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        r.top = (BARRA * sc()).round() as i32;
        let _ = c.SetBounds(r);
    }
}
fn ajustar_documento(h: HWND, c: &ICoreWebView2Controller) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetClientRect(h, &mut r);
        let _ = c.SetBounds(r);
    }
}

/// o que vale para a janela principal e para as de documento
unsafe fn configurar(h: HWND, c: &ICoreWebView2Controller) -> comum::windows::core::Result<ICoreWebView2> {
    let w = c.CoreWebView2()?;
    if let Ok(c2) = c.cast::<ICoreWebView2Controller2>() {
        // o fundo antes da página pintar (sem o clarão branco no escuro)
        let k = if dark() { 30 } else { 246 };
        let _ = c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: k, G: k, B: k });
    }
    if let Ok(s) = w.Settings() {
        let _ = s.SetAreDevToolsEnabled(tem_arg("--devtools"));
        let _ = s.SetIsStatusBarEnabled(false);
        if let Ok(s4) = s.cast::<ICoreWebView2Settings4>() {
            let _ = s4.SetIsGeneralAutofillEnabled(false);
            let _ = s4.SetIsPasswordAutosaveEnabled(false);
        }
    }
    tema(&w);
    let mut tok = Default::default();
    w.add_NavigationStarting(
        &NavigationStartingEventHandler::create(Box::new(|_, args| {
            if let Some(args) = args {
                let url = texto_de(|u| unsafe { args.Uri(u) });
                if !da_apple(&url) {
                    let _ = args.SetCancel(true);
                    abrir_fora(&url);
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
            if url.is_empty() || da_apple(&url) {
                nova_janela(args);
            } else {
                abrir_fora(&url);
                unsafe { args.SetHandled(true)? };
            }
            Ok(())
        })),
        &mut tok,
    )?;
    // Ctrl+W com o foco na página
    let janela = h.0 as isize;
    c.add_AcceleratorKeyPressed(
        &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut vk = 0u32;
            unsafe {
                let _ = args.KeyEventKind(&mut kind);
                let _ = args.VirtualKey(&mut vk);
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && vk == 'W' as u32 && key_down(VK_CONTROL.0) && !key_down(VK_MENU.0) {
                    let _ = args.SetHandled(true);
                    let _ = PostMessageW(HWND(janela as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
            Ok(())
        })),
        &mut tok,
    )?;
    Ok(w)
}

// ---------------------------------------------------------------- as janelas de documento
extern "system" fn proc_documento(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    let controller = || com(|a| a.documentos.iter().find(|d| d.0 == h.0 as isize).map(|d| d.1.clone()));
    unsafe {
        match m {
            WM_SIZE => {
                if let Some(c) = controller() {
                    ajustar_documento(h, &c);
                    let _ = c.SetIsVisible(w_.0 as u32 != SIZE_MINIMIZED);
                }
                return LRESULT(0);
            }
            WM_MOVE | WM_MOVING => {
                if let Some(c) = controller() {
                    let _ = c.NotifyParentWindowPositionChanged();
                }
            }
            WM_SETFOCUS => {
                if let Some(c) = controller() {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                return LRESULT(0);
            }
            WM_DESTROY => {
                let c = controller();
                let fim = com(|a| {
                    a.documentos.retain(|d| d.0 != h.0 as isize);
                    a.documentos.is_empty() && !a.principal_aberta
                });
                if let Some(c) = c {
                    let _ = c.Close();
                }
                if fim {
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w_, l)
    }
}

fn criar_janela_documento() -> Option<HWND> {
    let (titulo, n) = com(|a| (a.site.nome, a.documentos.len() as i32));
    unsafe {
        let inst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let c = wz(CLASSE_DOC);
        let t = wz(titulo);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc_documento),
            hInstance: inst,
            lpszClassName: pc(&c),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(inst, PCWSTR(1 as *const u16)).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        // um pouco abaixo e à direita da principal, em cascata
        let mut r = RECT::default();
        let _ = GetWindowRect(HWND(com(|a| a.principal) as *mut _), &mut r);
        let k = sc();
        let passo = (26.0 * k) as i32 * (n % 8 + 1);
        let (x, y, largura, altura) = if r.right > r.left && com(|a| a.principal_aberta) { (r.left + passo, r.top + passo, r.right - r.left, r.bottom - r.top) } else { (CW_USEDEFAULT, CW_USEDEFAULT, (1180.0 * k) as i32, (780.0 * k) as i32) };
        CreateWindowExW(WINDOW_EX_STYLE(0), pc(&c), pc(&t), WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, x, y, largura, altura, None, None, inst, None).ok()
    }
}

fn nova_janela(args: ICoreWebView2NewWindowRequestedEventArgs) {
    let Some(env) = com(|a| a.env.clone()) else { return };
    let Ok(espera) = (unsafe { args.GetDeferral() }) else { return };
    let Some(h) = criar_janela_documento() else {
        unsafe {
            let _ = espera.Complete();
        }
        return;
    };
    let hw = h.0 as isize;
    let feito = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, c| {
        let h = HWND(hw as *mut _);
        let r = (|| -> comum::windows::core::Result<()> {
            let c = c.filter(|_| res.is_ok()).ok_or_else(comum::windows::core::Error::empty)?;
            com(|a| a.documentos.push((hw, c.clone())));
            let w = unsafe { configurar(h, &c)? };
            let mut tok = Default::default();
            unsafe {
                w.add_DocumentTitleChanged(
                    &DocumentTitleChangedEventHandler::create(Box::new(move |w, _| {
                        if let Some(w) = w {
                            let t = texto_de(|u| w.DocumentTitle(u));
                            if !t.is_empty() {
                                let t = wz(&t);
                                let _ = SetWindowTextW(HWND(hw as *mut _), pc(&t));
                            }
                        }
                        Ok(())
                    })),
                    &mut tok,
                )?;
                w.add_WindowCloseRequested(
                    &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                        let _ = DestroyWindow(HWND(hw as *mut _));
                        Ok(())
                    })),
                    &mut tok,
                )?;
                args.SetNewWindow(&w)?;
                args.SetHandled(true)?;
            }
            ajustar_documento(h, &c);
            unsafe {
                let _ = c.SetIsVisible(true);
                let _ = ShowWindow(h, SW_SHOWNORMAL);
                let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
            Ok(())
        })();
        unsafe {
            if r.is_err() {
                let _ = args.SetHandled(true);
                let _ = DestroyWindow(h);
            }
            let _ = espera.Complete();
        }
        Ok(())
    }));
    unsafe {
        if env.CreateCoreWebView2Controller(h, &feito).is_err() {
            let _ = DestroyWindow(h);
        }
    }
}

// ---------------------------------------------------------------- a janela principal
fn falhou(mensagem: &str) {
    let m = tr(mensagem);
    com(|a| a.erro = m);
    invalidate();
}

fn pasta_dos_dados() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("WacOS").join("iCloud")
}

fn criar_web(h: HWND) {
    let pasta = pasta_dos_dados();
    let _ = std::fs::create_dir_all(&pasta);
    let dados = wz(&pasta.to_string_lossy());
    // as mesmas opções em todos estes apps: processos com a mesma pasta só abrem com opções iguais
    let opts = CoreWebView2EnvironmentOptions::default();
    unsafe {
        opts.set_language(comum::idioma::INFO[comum::idioma::current()].locale.to_string());
    }
    let hw = h.0 as isize;
    let pronto = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |res, env| {
        let Some(env) = env.filter(|_| res.is_ok()) else {
            falhou(NAO_ABRIU);
            return Ok(());
        };
        com(|a| a.env = Some(env.clone()));
        let feito = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, c| {
            let Some(c) = c.filter(|_| res.is_ok()) else {
                falhou(NAO_ABRIU);
                return Ok(());
            };
            unsafe { montar(HWND(hw as *mut _), c) }
        }));
        unsafe { env.CreateCoreWebView2Controller(HWND(hw as *mut _), &feito) }
    }));
    let r = unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), pc(&dados), &ICoreWebView2EnvironmentOptions::from(opts), &pronto) };
    if r.is_err() {
        falhou(SEM_WEBVIEW2);
    }
}

unsafe fn montar(h: HWND, c: ICoreWebView2Controller) -> comum::windows::core::Result<()> {
    let w = configurar(h, &c)?;
    com(|a| {
        a.controller = Some(c.clone());
        a.web = Some(w.clone());
    });
    ajustar();
    let _ = c.SetIsVisible(true);
    let mut tok = Default::default();
    w.add_DocumentTitleChanged(
        &DocumentTitleChangedEventHandler::create(Box::new(|w, _| {
            if let Some(w) = w {
                let t = texto_de(|u| unsafe { w.DocumentTitle(u) });
                com(|a| a.titulo = t);
                invalidate();
            }
            Ok(())
        })),
        &mut tok,
    )?;
    w.add_HistoryChanged(
        &HistoryChangedEventHandler::create(Box::new(|w, _| {
            if let Some(w) = w {
                let mut b = BOOL(0);
                let _ = unsafe { w.CanGoBack(&mut b) };
                com(|a| a.pode_voltar = b.as_bool());
                invalidate();
            }
            Ok(())
        })),
        &mut tok,
    )?;
    w.add_NavigationCompleted(
        &NavigationCompletedEventHandler::create(Box::new(|_, _| {
            com(|a| a.carregou = true);
            invalidate();
            Ok(())
        })),
        &mut tok,
    )?;
    let url = wz(&arg_valor("--url").filter(|u| da_apple(u)).unwrap_or_else(|| com(|a| a.site.url.to_string())));
    w.Navigate(pc(&url))?;
    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
    Ok(())
}

// ---------------------------------------------------------------- a barra
const B_VOLTAR: u8 = 1;
const B_RECARREGAR: u8 = 2;
const B_INICIO: u8 = 3;

fn paint() {
    if !begin_paint() {
        return;
    }
    let e = dark();
    let sz = size();
    let texto_c = if e { rgb(245, 245, 247, 1.0) } else { rgb(29, 29, 31, 1.0) };
    let cinza = if e { rgb(152, 152, 157, 1.0) } else { rgb(134, 134, 139, 1.0) };
    let apagado = rgb(134, 134, 139, 0.4);
    clear(if e { rgb(30, 30, 30, 1.0) } else { rgb(246, 246, 246, 1.0) });
    fill(rf(0.0, BARRA - 0.5, sz.width, BARRA), if e { rgb(0, 0, 0, 0.5) } else { rgb(0, 0, 0, 0.12) }, 0.0);
    let (titulo, pode_voltar, carregou, erro, tf, tf_centro, nome) = com(|a| {
        a.hits.clear();
        (a.titulo.clone(), a.pode_voltar, a.carregou, a.erro.clone(), a.tf.clone().unwrap(), a.tf_centro.clone().unwrap(), a.site.nome)
    });
    // os três botões da janela ficam à esquerda (ou à direita, com semaforos_direita)
    let esq = if bar() > 0.0 { comum::semaforo::faixa_esq() } else { 0.0 };
    let dir = if bar() > 0.0 && comum::semaforo::direita() { 84.0 } else { 0.0 };
    let mut botoes = Vec::new();
    let mut botao = |k: u8, x: f32, ativo: bool| {
        let r = rf(x, 10.0, x + 32.0, 42.0);
        glass_button(r, e, false);
        let c = if ativo { texto_c } else { apagado };
        let m = pt(x + 16.0, 26.0);
        match k {
            B_VOLTAR => polyline(&[pt(m.x + 3.0, m.y - 6.0), pt(m.x - 3.0, m.y), pt(m.x + 3.0, m.y + 6.0)], c, 1.8, false),
            B_INICIO => {
                // a grade: a lista de documentos ou a caixa de entrada
                for (dx, dy) in [(-6.0, -6.0), (1.0, -6.0), (-6.0, 1.0), (1.0, 1.0)] {
                    fill(rf(m.x + dx, m.y + dy, m.x + dx + 5.0, m.y + dy + 5.0), c, 1.0);
                }
            }
            _ => {
                let p: Vec<_> = (0..=20).map(|i| (40.0 + i as f32 * 14.0).to_radians()).map(|a| pt(m.x + 6.5 * a.cos(), m.y + 6.5 * a.sin())).collect();
                polyline(&p, c, 1.6, false);
                let fim = p[p.len() - 1];
                polyline(&[pt(fim.x - 3.5, fim.y - 1.0), fim, pt(fim.x + 0.5, fim.y - 4.0)], c, 1.6, false);
            }
        }
        if ativo {
            botoes.push((k, r));
            bar_button(r);
        }
    };
    let x = esq + 10.0;
    botao(B_VOLTAR, x, pode_voltar);
    botao(B_INICIO, x + 40.0, true);
    botao(B_RECARREGAR, sz.width - dir - 42.0, true);
    com(|a| a.hits = botoes);
    text(&if titulo.is_empty() { tr(nome) } else { titulo.clone() }, &tf, rf(x + 88.0, 0.0, sz.width - dir - 54.0, BARRA), texto_c);
    let corpo = rf(40.0, BARRA, sz.width - 40.0, sz.height);
    if !erro.is_empty() {
        text(&erro, &tf_centro, corpo, cinza);
    } else if !carregou {
        text(&tr("Carregando…"), &tf_centro, corpo, cinza);
    }
    end_paint();
}

fn clicar(x: f32, y: f32) {
    let Some(k) = com(|a| a.hits.iter().find(|h| in_rect(&h.1, x, y)).map(|h| h.0)) else { return };
    let Some(w) = com(|a| a.web.clone()) else { return };
    unsafe {
        match k {
            B_VOLTAR => {
                let _ = w.GoBack();
            }
            B_RECARREGAR => {
                let _ = w.Reload();
            }
            _ => {
                let url = wz(&com(|a| a.site.url.to_string()));
                let _ = w.Navigate(pc(&url));
            }
        }
    }
}

extern "system" fn proc_(h: HWND, m: u32, w_: WPARAM, l: LPARAM) -> LRESULT {
    let controller = || com(|a| a.controller.clone());
    unsafe {
        match m {
            WM_PAINT => return wm_paint(h, paint),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SIZE => {
                on_size(l);
                ajustar();
                if let Some(c) = controller() {
                    let _ = c.SetIsVisible(w_.0 as u32 != SIZE_MINIMIZED);
                }
                return LRESULT(0);
            }
            WM_MOVE | WM_MOVING => {
                if let Some(c) = controller() {
                    let _ = c.NotifyParentWindowPositionChanged();
                }
            }
            WM_DPICHANGED => {
                on_dpi(w_, l);
                ajustar();
                return LRESULT(0);
            }
            WM_SETTINGCHANGE => {
                if let Some(w) = com(|a| a.web.clone()) {
                    tema(&w);
                }
                invalidate();
                return LRESULT(0);
            }
            WM_SETFOCUS => {
                if let Some(c) = controller() {
                    let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
                return LRESULT(0);
            }
            WM_LBUTTONDOWN => {
                let s_ = sc();
                clicar(get_x_lparam(l) as f32 / s_, get_y_lparam(l) as f32 / s_);
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                if w_.0 == 'W' as usize && key_down(VK_CONTROL.0) {
                    let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
                    return LRESULT(0);
                }
            }
            WM_DESTROY => {
                let (c, fim) = com(|a| {
                    a.principal_aberta = false;
                    a.web = None;
                    (a.controller.take(), a.documentos.is_empty())
                });
                if let Some(c) = c {
                    let _ = c.Close();
                }
                // com documentos abertos o app continua, como no Mac
                if fim {
                    PostQuitMessage(0);
                }
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(h, m, w_, l)
    }
}

pub fn rodar(site: Site) {
    if !app2d::init() {
        std::process::exit(1);
    }
    // um de cada, como no Mac
    if let Some(h) = find_window(site.classe) {
        unsafe {
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            let _ = SetForegroundWindow(h);
        }
        return;
    }
    let tf = fmt_full(13.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_LEADING, false, None);
    let tf_centro = fmt_full(14.0, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_TEXT_ALIGNMENT_CENTER, true, None);
    A.with(|a| {
        *a.borrow_mut() = Some(App {
            site,
            env: None,
            principal: 0,
            controller: None,
            web: None,
            titulo: String::new(),
            pode_voltar: false,
            carregou: false,
            erro: String::new(),
            tf: Some(tf),
            tf_centro: Some(tf_centro),
            hits: Vec::new(),
            documentos: Vec::new(),
            principal_aberta: true,
        })
    });
    set_bar_sempre();
    set_bar_wanted(BARRA);
    let Some(h) = create_main(site.classe, &tr(site.nome), proc_, 1180, 780) else { std::process::exit(1) };
    com(|a| a.principal = h.0 as isize);
    show(h, SW_SHOWNORMAL);
    criar_web(h);
    std::process::exit(run());
}

#[cfg(test)]
mod testes {
    use super::da_apple;

    #[test]
    fn so_a_apple_fica_no_app() {
        for u in ["https://www.icloud.com/pages/", "https://idmsa.apple.com/appleauth", "https://cvws.icloud-content.com/B/x", "https://APPLE.com:443/", "about:blank", "blob:https://www.icloud.com/1"] {
            assert!(da_apple(u), "{u}");
        }
        for u in ["http://www.icloud.com/", "https://icloud.com.exemplo.net/", "https://naoapple.com/", "https://apple.com@exemplo.net/", "https://exemplo.net/?u=https://apple.com", "file:///C:/x", "javascript:alert(1)", ""] {
            assert!(!da_apple(u), "{u}");
        }
    }
}
