//! Build de diagnóstico (não vai para o main): quanto da thread da interface cada coisa gasta. A cada 30 s uma linha
//! "medidor:" por item no shell.log, em % de um núcleo.
use std::cell::RefCell;
use std::collections::HashMap;

#[link(name = "kernel32")]
extern "system" {
    fn QueryThreadCycleTime(thread: isize, ciclos: *mut u64) -> i32;
}

fn ciclos() -> u64 {
    let mut c = 0;
    unsafe {
        QueryThreadCycleTime(-2, &mut c); // -2: a própria thread
    }
    c
}

fn relogio() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

#[derive(Default)]
struct Conta {
    itens: HashMap<String, (u64, u32)>,
    desde: (u64, u64),
}

thread_local!(static CONTA: RefCell<Conta> = RefCell::new(Conta::default()));

pub struct Medida(String, u64);

/// conta os ciclos desta thread até o fim do escopo
pub fn m(nome: impl Into<String>) -> Medida {
    Medida(nome.into(), ciclos())
}

impl Drop for Medida {
    fn drop(&mut self) {
        soma(std::mem::take(&mut self.0), ciclos().saturating_sub(self.1));
    }
}

fn soma(nome: String, c: u64) {
    CONTA.with(|x| {
        let mut x = x.borrow_mut();
        let e = x.itens.entry(nome).or_default();
        e.0 += c;
        e.1 += 1;
    });
}

pub fn evento(nome: String) {
    soma(nome, 0);
}

/// chamada pelo laço de mensagens: a cada 30 s grava e zera
pub fn talvez_gravar() {
    let (agora, c) = (relogio(), ciclos());
    let pronto = CONTA.with(|x| {
        let mut x = x.borrow_mut();
        if x.desde.0 == 0 {
            x.desde = (agora, c);
        }
        // o TSC destes processadores anda entre 2 e 4 GHz: ~30 s
        if agora - x.desde.0 < 80_000_000_000 {
            return None;
        }
        let v = std::mem::take(&mut x.itens);
        let d = x.desde;
        x.desde = (agora, c);
        Some((v, d))
    });
    let Some((v, (t0, c0))) = pronto else { return };
    let total = (agora - t0) as f64;
    let mut v: Vec<_> = v.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(b.1 .1.cmp(&a.1 .1)));
    crate::log!("medidor: ===== thread da interface {:.1}% de um núcleo", (c - c0) as f64 * 100.0 / total);
    for (i, (nome, (cic, n))) in v.into_iter().enumerate() {
        if i >= 30 && !nome.starts_with("barra mudou") && !nome.starts_with("  trecho") {
            continue;
        }
        crate::log!("medidor: {:5.1}% {n:6}x {nome}", cic as f64 * 100.0 / total);
    }
    gravar_threads();
}

/// cronômetro por trechos: cada marca soma o que passou desde a anterior
pub struct Etapas(u64);

pub fn etapas() -> Etapas {
    Etapas(ciclos())
}

impl Etapas {
    pub fn marca(&mut self, nome: &str) {
        let c = ciclos();
        soma(format!("  trecho: {nome}"), c.saturating_sub(self.0));
        self.0 = ciclos();
    }
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Thread32First(h: isize, e: *mut [u32; 7]) -> i32;
    fn Thread32Next(h: isize, e: *mut [u32; 7]) -> i32;
    fn OpenThread(acesso: u32, herda: i32, tid: u32) -> isize;
    fn GetThreadTimes(h: isize, c: *mut u64, e: *mut u64, k: *mut u64, u: *mut u64) -> i32;
    fn GetThreadDescription(h: isize, nome: *mut *mut u16) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn LocalFree(p: *mut u16) -> *mut u16;
    fn GetCurrentProcessId() -> u32;
    fn GetTickCount64() -> u64;
}

/// (tid -> tempo de CPU em unidades de 100 ns) da volta anterior, e quando
static LINHAS: std::sync::Mutex<(Option<HashMap<u32, u64>>, u64)> = std::sync::Mutex::new((None, 0));

/// as threads do processo que mais gastaram desde a última volta
fn gravar_threads() {
    let mut antes = LINHAS.lock().unwrap_or_else(|e| e.into_inner());
    let agora = unsafe { GetTickCount64() };
    let mut novo = HashMap::new();
    let mut top: Vec<(u64, u32, String)> = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(4, 0); // TH32CS_SNAPTHREAD
        if snap == -1 {
            return;
        }
        let pid = GetCurrentProcessId();
        let mut e = [0u32; 7];
        e[0] = 28;
        let mut ok = Thread32First(snap, &mut e);
        while ok != 0 {
            if e[3] == pid {
                let h = OpenThread(0x0800, 0, e[2]); // THREAD_QUERY_LIMITED_INFORMATION
                if h != 0 {
                    let (mut c, mut s, mut k, mut u) = (0u64, 0u64, 0u64, 0u64);
                    if GetThreadTimes(h, &mut c, &mut s, &mut k, &mut u) != 0 {
                        let t = k + u;
                        novo.insert(e[2], t);
                        let gasto = t - antes.0.as_ref().and_then(|m| m.get(&e[2])).copied().unwrap_or(0).min(t);
                        let mut p: *mut u16 = std::ptr::null_mut();
                        let mut nome = String::new();
                        if GetThreadDescription(h, &mut p) >= 0 && !p.is_null() {
                            let mut n = 0;
                            while *p.add(n) != 0 {
                                n += 1;
                            }
                            nome = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                            LocalFree(p);
                        }
                        top.push((gasto, e[2], nome));
                    }
                    CloseHandle(h);
                }
            }
            ok = Thread32Next(snap, &mut e);
        }
        CloseHandle(snap);
    }
    if antes.0.is_some() {
        let ms = (agora - antes.1).max(1) as f64;
        let total: u64 = top.iter().map(|x| x.0).sum();
        crate::log!("medidor: ===== processo inteiro {:.1}% de um núcleo, {} threads", total as f64 / 100.0 / ms, top.len());
        top.sort_by(|a, b| b.0.cmp(&a.0));
        for (gasto, tid, nome) in top.into_iter().take(8) {
            crate::log!("medidor: {:5.1}% thread {tid} {nome}", gasto as f64 / 100.0 / ms);
        }
    }
    *antes = (Some(novo), agora);
}
