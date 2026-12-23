//! Abas como as do Terminal do macOS: cada aba é um shell próprio. O estado da aba da frente fica nos campos de
//! sempre do `App` (o resto do programa não muda); as outras ficam guardadas em `App::abas` e trocam de lugar com eles
//! ao mudar de aba, ou enquanto a saída de um shell de trás é lida.

use super::*;

pub const ABA_H: f32 = 28.0;
/// largura do botão + à direita das abas
const MAIS_W: f32 = 30.0;

#[derive(Default)]
pub struct Aba {
    /// identifica o shell nas mensagens das threads (não muda quando as abas trocam de lugar)
    pub id: u32,
    scr: Screen,
    ps: Parser,
    reply: String,
    view: i32,
    view_cima: i32,
    has_sel: bool,
    sel_a: POINT,
    sel_b: POINT,
    is_cmd: bool,
    shell_name: String,
    run: String,
    pc: HPCON,
    in_write: HANDLE,
    proc_: HANDLE,
    high: u16,
}

impl Aba {
    /// a aba com que a janela abre: o estado dela já está nos campos do App
    pub fn primeira() -> Aba {
        Aba { id: 1, ..Default::default() }
    }
}

/// o que está sob o ponteiro na faixa das abas
#[derive(Clone, Copy, PartialEq)]
pub enum Alvo {
    Nada,
    Aba(usize),
    Fechar(usize),
    Mais,
}

pub fn varias() -> bool {
    a().abas.len() > 1
}
/// onde começa o texto do terminal (embaixo do título e, com mais de uma aba, da faixa delas)
pub fn topo() -> f32 {
    TITLE_H + if varias() { ABA_H } else { 0.0 }
}

/// troca o estado da frente pelo guardado em `abas[i]`
fn troca(i: usize) {
    let app = a();
    let t = &mut app.abas[i];
    std::mem::swap(&mut app.scr, &mut t.scr);
    std::mem::swap(&mut app.ps, &mut t.ps);
    std::mem::swap(&mut app.reply, &mut t.reply);
    std::mem::swap(&mut app.view, &mut t.view);
    std::mem::swap(&mut app.view_cima, &mut t.view_cima);
    std::mem::swap(&mut app.has_sel, &mut t.has_sel);
    std::mem::swap(&mut app.sel_a, &mut t.sel_a);
    std::mem::swap(&mut app.sel_b, &mut t.sel_b);
    std::mem::swap(&mut app.is_cmd, &mut t.is_cmd);
    std::mem::swap(&mut app.shell_name, &mut t.shell_name);
    std::mem::swap(&mut app.run, &mut t.run);
    std::mem::swap(&mut app.pc, &mut t.pc);
    std::mem::swap(&mut app.in_write, &mut t.in_write);
    std::mem::swap(&mut app.proc_, &mut t.proc_);
    std::mem::swap(&mut app.high, &mut t.high);
}

pub fn mostrar(n: usize) {
    let atual = a().atual;
    if n >= a().abas.len() || n == atual {
        return;
    }
    troca(atual); // guarda a da frente
    troca(n);
    a().atual = n;
    a().selecting = false;
    a().mouse_down = false;
    a().alvo = Alvo::Nada;
    apply_size(); // a janela pode ter mudado de tamanho enquanto a aba estava atrás
    set_title();
    invalidate();
}

pub fn proxima(passo: i32) {
    let n = a().abas.len() as i32;
    if n > 1 {
        mostrar((a().atual as i32 + passo).rem_euclid(n) as usize);
    }
}

/// acrescenta uma aba vazia depois das outras e a traz para a frente (sem shell)
fn abrir_vazia(is_cmd: bool, pasta: &str) -> u32 {
    let (cols, rows) = (a().scr.cols, a().scr.rows);
    let id = a().proximo_id;
    a().proximo_id += 1;
    let mut t = Aba { id, is_cmd, ..Default::default() };
    t.scr.cwd = pasta.to_string();
    t.scr.init(cols, rows);
    a().abas.push(t);
    let n = a().abas.len() - 1;
    let atual = a().atual;
    troca(atual);
    troca(n);
    a().atual = n;
    a().selecting = false;
    a().mouse_down = false;
    id
}

/// Ctrl+Shift+T: outra aba com o mesmo shell, na pasta da atual
pub fn nova() {
    let anterior = a().atual;
    let (is_cmd, pasta) = (a().is_cmd, a().scr.cwd.clone());
    let id = abrir_vazia(is_cmd, &pasta);
    apply_size(); // a faixa das abas tira duas linhas do texto
    let pasta = if std::path::Path::new(&pasta).is_dir() { pasta } else { std::env::var("USERPROFILE").unwrap_or_default() };
    if !start_shell(&pasta, a().scr.cols, a().scr.rows, id) {
        let n = a().atual;
        mostrar(anterior);
        encerrar(a().abas.remove(n));
        apply_size();
        message_box(&tr("Não foi possível abrir o shell."), &tr("Terminal"), MB_ICONERROR);
    }
    set_title();
    invalidate();
}

/// --foto --abas: uma segunda aba de exemplo, sem shell
pub fn exemplo() {
    abrir_vazia(false, "C:\\Users\\Alex\\Documents");
    a().shell_name = "powershell".into();
    feed(b"PS C:\\Users\\Alex\\Documents> ");
    set_title();
}

/// fecha o pseudoconsole e o processo de uma aba já fora da lista
fn encerrar(t: Aba) {
    fecha_shell(t.pc, t.proc_, t.in_write);
}
fn fecha_shell(pc_: HPCON, proc_: HANDLE, in_write: HANDLE) {
    unsafe {
        if !pc_.is_invalid() {
            ClosePseudoConsole(pc_);
        }
        if !proc_.is_invalid() {
            let _ = TerminateProcess(proc_, 0);
            let _ = CloseHandle(proc_);
        }
        if !in_write.is_invalid() {
            let _ = CloseHandle(in_write);
        }
    }
}
/// ao destruir a janela: todos os shells
pub fn encerrar_todas() {
    fecha_shell(std::mem::take(&mut a().pc), std::mem::take(&mut a().proc_), std::mem::take(&mut a().in_write));
    for t in std::mem::take(&mut a().abas) {
        encerrar(t);
    }
}

/// fecha a aba `i`; a última fecha a janela
pub fn fechar(i: usize) {
    if i >= a().abas.len() {
        return;
    }
    if a().abas.len() == 1 {
        unsafe {
            let _ = PostMessageW(a().hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        return;
    }
    if i == a().atual {
        mostrar(if i + 1 < a().abas.len() { i + 1 } else { i - 1 });
    }
    let t = a().abas.remove(i);
    if a().atual > i {
        a().atual -= 1;
    }
    encerrar(t);
    a().alvo = Alvo::Nada;
    apply_size();
    set_title();
    invalidate();
}

/// o shell `id` terminou: fecha a aba dele (ou a janela, se for a única)
pub fn terminou(h: HWND, id: u32) {
    let Some(i) = a().abas.iter().position(|t| t.id == id) else { return };
    if a().abas.len() == 1 {
        unsafe {
            let _ = DestroyWindow(h);
        }
    } else {
        fechar(i);
    }
}

/// saída de um shell, da aba da frente ou de uma de trás
pub fn saida(id: u32, dados: &[u8]) {
    let Some(i) = a().abas.iter().position(|t| t.id == id) else { return };
    let atual = a().atual;
    if i != atual {
        troca(atual);
        troca(i);
    }
    let antes = a().scr.cwd.clone();
    let hb = a().scr.history.len();
    feed(dados);
    if !a().reply.is_empty() {
        let r = std::mem::take(&mut a().reply);
        send(r.as_bytes());
    }
    if a().view > 0 {
        // olhando o histórico: fica parado
        a().view = hist_count().min(a().view + (a().scr.history.len() as i32 - hb as i32));
    }
    if a().dividido && a().view_cima > 0 {
        // o painel de cima também não anda com a saída nova
        a().view_cima = hist_count().min(a().view_cima + (a().scr.history.len() as i32 - hb as i32));
    }
    let mudou = a().scr.cwd != antes;
    if i != atual {
        troca(i);
        troca(atual);
    } else if mudou {
        set_title();
    }
}

/// o que está em (x, y), em pontos
pub fn alvo(x: f32, y: f32) -> Alvo {
    if !varias() || y < TITLE_H || y >= TITLE_H + ABA_H {
        return Alvo::Nada;
    }
    let larg = client().0;
    if x >= larg - MAIS_W {
        return Alvo::Mais;
    }
    let n = a().abas.len();
    let w_ = (larg - MAIS_W) / n as f32;
    let i = ((x / w_).max(0.0) as usize).min(n - 1);
    if x - i as f32 * w_ < 24.0 {
        Alvo::Fechar(i)
    } else {
        Alvo::Aba(i)
    }
}

fn nome(cwd: &str, shell: &str) -> String {
    let d = cwd.trim_end_matches(['\\', '/']);
    let d = d.rsplit(['\\', '/']).next().unwrap_or("");
    if d.is_empty() {
        shell.to_string()
    } else {
        format!("{d} — {shell}")
    }
}

/// a faixa das abas, embaixo do título
pub unsafe fn desenhar(rt: &ID2D1RenderTarget, br: &ID2D1SolidColorBrush, sw: f32) {
    if !varias() {
        return;
    }
    let (y0, y1) = (TITLE_H, TITLE_H + ABA_H);
    br.SetColor(&col(0.17, 0.17, 0.175, 1.0));
    rt.FillRectangle(&rf(0.0, y0, sw, y1), br);
    let n = a().abas.len();
    let w_ = (sw - MAIS_W) / n as f32;
    let alvo = a().alvo;
    for i in 0..n {
        let x = i as f32 * w_;
        let r = rf(x, y0, x + w_, y1);
        let da_frente = i == a().atual;
        let sobre = alvo == Alvo::Aba(i) || alvo == Alvo::Fechar(i);
        if da_frente || sobre {
            br.SetColor(&if da_frente { col(0.27, 0.27, 0.28, 1.0) } else { col(0.21, 0.21, 0.22, 1.0) });
            rt.FillRectangle(&r, br);
        }
        br.SetColor(&col(0.0, 0.0, 0.0, 0.45));
        ln(rt, br, r.right - 0.5, y0, r.right - 0.5, y1, 1.0);
        if sobre {
            let c = pt(x + 14.0, y0 + ABA_H / 2.0);
            if alvo == Alvo::Fechar(i) {
                br.SetColor(&col(1.0, 1.0, 1.0, 0.14));
                rt.FillRoundedRectangle(&rr(rf(c.x - 8.0, c.y - 8.0, c.x + 8.0, c.y + 8.0), 4.0, 4.0), br);
            }
            br.SetColor(&col(1.0, 1.0, 1.0, 0.8));
            ln(rt, br, c.x - 3.0, c.y - 3.0, c.x + 3.0, c.y + 3.0, 1.2);
            ln(rt, br, c.x - 3.0, c.y + 3.0, c.x + 3.0, c.y - 3.0, 1.2);
        }
        let t = if da_frente { nome(&a().scr.cwd, &a().shell_name) } else { nome(&a().abas[i].scr.cwd, &a().abas[i].shell_name) };
        let t = w(&t);
        let area = rf(x + 24.0, y0, (x + w_ - 8.0).max(x + 24.0), y1);
        let mut tw = 0.0;
        if let Ok(tl) = dw().CreateTextLayout(&t, &a().tf_title, 4000.0, ABA_H) {
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = tl.GetMetrics(&mut m);
            tw = m.widthIncludingTrailingWhitespace;
        }
        let tx = (x + (w_ - tw) / 2.0).max(area.left);
        br.SetColor(&col(1.0, 1.0, 1.0, if da_frente { 0.85 } else { 0.5 }));
        rt.DrawText(&t, &a().tf_title, &rf(tx, y0, area.right, y1), br, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
    }
    let c = pt(sw - MAIS_W / 2.0, y0 + ABA_H / 2.0);
    if alvo == Alvo::Mais {
        br.SetColor(&col(1.0, 1.0, 1.0, 0.12));
        rt.FillRoundedRectangle(&rr(rf(c.x - 10.0, c.y - 10.0, c.x + 10.0, c.y + 10.0), 5.0, 5.0), br);
    }
    br.SetColor(&col(1.0, 1.0, 1.0, 0.7));
    ln(rt, br, c.x - 5.0, c.y, c.x + 5.0, c.y, 1.3);
    ln(rt, br, c.x, c.y - 5.0, c.x, c.y + 5.0, 1.3);
    br.SetColor(&col(0.0, 0.0, 0.0, 0.55));
    ln(rt, br, 0.0, y1 - 0.5, sw, y1 - 0.5, 1.0);
}
