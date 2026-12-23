//! As playlists na tela: a seção da barra lateral, a lista da playlist aberta, os menus do botão direito e o nome
//! editado no lugar, como no Música do Mac.

use comum::ctxmenu::{self, Item};

use comum::listas as pls;
use super::*;

const LINHA: f32 = 30.0;
pub const ARQUIVO: &str = "musica-playlists.txt";

fn salvar() {
    pls::salvar(ARQUIVO, &a().playlists);
}

/// onde começa o título "Playlists" (embaixo das quatro vistas), nos dois desenhos da barra lateral
fn topo() -> f32 {
    if bar() > 0.0 {
        212.0
    } else {
        a().tb + 172.0
    }
}
/// a área que rola com as playlists
fn area(altura: f32) -> RectF {
    rf(0.0, topo() + 24.0, a().sb, altura - 6.0)
}
fn linha(j: usize) -> RectF {
    let y = topo() + 24.0 + j as f32 * LINHA - a().side_scroll;
    rf(10.0, y, a().sb - 10.0, y + LINHA)
}
fn rolagem_max(altura: f32) -> f32 {
    let ar = area(altura);
    (a().playlists.len() as f32 * LINHA - (ar.bottom - ar.top)).max(0.0)
}
pub fn rolar(d: f32) {
    field_close();
    a().side_scroll = (a().side_scroll + d).clamp(0.0, rolagem_max(size().height));
    invalidate();
}

pub fn pintar_lateral(altura: f32, gg: bool, dark: bool, text_c: Cor, gray: Cor, pink: Cor) {
    let t = topo();
    text(&tr("Playlists"), tf(if gg { "sec" } else { "small" }), rf(16.0, t, a().sb - 34.0, t + 20.0), gray);
    let mais = rf(a().sb - 34.0, t - 2.0, a().sb - 12.0, t + 20.0);
    text("\u{E710}", tf("icons"), mais, gray);
    hit(30, 0, mais);
    let ar = area(altura);
    a().side_scroll = a().side_scroll.clamp(0.0, rolagem_max(altura));
    push_clip(ar);
    for j in 0..a().playlists.len() {
        let r = linha(j);
        if r.bottom < ar.top || r.top > ar.bottom {
            continue;
        }
        let on = a().view == 4 && a().pl == j;
        if on {
            fill(r, if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.07) }, 8.0);
        }
        let x = if gg { 26.0 } else { 14.0 };
        text("\u{E8FD}", tf("icons"), rf(x, r.top, x + 22.0, r.bottom), pink);
        let nome = a().playlists[j].name.clone();
        text(&nome, tf(if on && gg { "sideb" } else { "side" }), rf(x + 29.0, r.top, r.right - 4.0, r.bottom), text_c);
        hit(31, j as i32, rf(r.left, r.top.max(ar.top), r.right, r.bottom.min(ar.bottom)));
    }
    pop_clip();
}

/// "12 músicas, 47 min" no alto da playlist; devolve a altura usada
pub fn pintar_resumo(r: RectF, gray: Cor) -> f32 {
    let a = a();
    if a.rows.is_empty() {
        return 0.0;
    }
    let min = (a.rows.iter().map(|&i| a.songs[i].secs).sum::<f64>() / 60.0).round() as i32;
    let n = a.rows.len() as i32;
    let t = if n == 1 { cf!(tr("1 música, %d min"), min) } else { cf!(tr("%d músicas, %d min"), n, min) };
    text(&t, tf("small"), r, gray);
    26.0
}

/// as linhas da playlist aberta, na ordem dela; o que não está no disco agora fica de fora (mas continua salvo)
pub fn linhas() {
    let a = a();
    a.rows.clear();
    a.row_pos.clear();
    let Some(p) = a.playlists.get(a.pl) else { return };
    let onde: HashMap<String, usize> = a.songs.iter().enumerate().map(|(i, s)| (s.path.to_lowercase(), i)).collect();
    for (pos, f) in p.files.iter().enumerate() {
        let Some(&i) = onde.get(&f.to_lowercase()) else { continue };
        let s = &a.songs[i];
        if matches(&s.title) || matches(&s.artist) || matches(&s.album) {
            a.rows.push(i);
            a.row_pos.push(pos);
        }
    }
}
/// músicas de playlists que estão fora da pasta Música entram na biblioteca
pub fn completar() {
    let mut tem: BTreeSet<String> = a().songs.iter().map(|s| s.path.to_lowercase()).collect();
    let faltam: Vec<String> = a().playlists.iter().flat_map(|p| p.files.iter()).filter(|f| !tem.contains(&f.to_lowercase())).cloned().collect();
    for f in faltam {
        if std::path::Path::new(&f).is_file() && tem.insert(f.to_lowercase()) {
            a().songs.push(read_song(&f));
        }
    }
}

fn mostrar_vista() {
    a().scroll = 0.0;
    a().sel_row = -1;
    build_rows();
    invalidate();
}
pub fn abrir(j: usize) {
    if j >= a().playlists.len() {
        return;
    }
    a().view = 4;
    a().pl = j;
    a().artist_sel.clear();
    a().album_sel.clear();
    mostrar_vista();
}
/// uma playlist nova (com as músicas dadas), aberta e com o nome pronto para digitar
pub fn nova(files: &[String]) {
    field_close();
    let nome = pls::nome_livre(&a().playlists, &tr("Nova Playlist"), None);
    let mut p = pls::Lista { name: nome, files: Vec::new() };
    pls::acrescentar(&mut p, files);
    a().playlists.push(p);
    salvar();
    let j = a().playlists.len() - 1;
    a().search.clear();
    a().side_scroll = rolagem_max(size().height);
    abrir(j);
    renomear(j);
}
/// o nome de uma playlist está sendo digitado
static DIGITANDO_NOME: Global<bool> = Global::new(false);
/// clique fora do nome que se digita: vale o que está escrito (a caixa de busca fica como está)
pub fn fim_do_nome() {
    if *DIGITANDO_NOME.get() {
        field_close();
    }
}
pub fn renomear(j: usize) {
    let Some(nome) = a().playlists.get(j).map(|p| p.name.clone()) else { return };
    let r = linha(j);
    let x = if bar() > 0.0 { 55.0 } else { 43.0 };
    field_open(rf(x, r.top + 5.0, r.right - 4.0, r.bottom - 5.0), &nome, 13.0, false, move |t, key| {
        *DIGITANDO_NOME.get() = false;
        if key != VK_ESCAPE.0 as i32 && !t.trim().is_empty() && j < a().playlists.len() {
            let n = pls::nome_livre(&a().playlists, &t, Some(j));
            a().playlists[j].name = n;
            salvar();
            invalidate();
        }
    });
    *DIGITANDO_NOME.get() = true;
}
fn apagar(j: usize) {
    let Some(nome) = a().playlists.get(j).map(|p| p.name.clone()) else { return };
    if message_box(&tr("Apagar esta playlist? As músicas continuam na biblioteca."), &nome, MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return;
    }
    a().playlists.remove(j);
    salvar();
    if a().view == 4 {
        if a().pl == j {
            a().view = 3;
            mostrar_vista();
        } else if a().pl > j {
            a().pl -= 1;
        }
    }
    invalidate();
}
fn tirar(k: usize) {
    let Some(&pos) = a().row_pos.get(k) else { return };
    let j = a().pl;
    if a().view != 4 || j >= a().playlists.len() || pos >= a().playlists[j].files.len() {
        return;
    }
    a().playlists[j].files.remove(pos);
    salvar();
    build_rows();
    a().sel_row = (k as i32).min(a().rows.len() as i32 - 1);
    invalidate();
}
fn mover(k: usize, d: i32) {
    // troca com a linha de cima ou de baixo na tela: entre elas pode haver músicas que não estão no disco agora
    let outra = k as i32 + d;
    let (Some(&pos), Some(&nova)) = (a().row_pos.get(k), usize::try_from(outra).ok().and_then(|o| a().row_pos.get(o))) else { return };
    let j = a().pl;
    if a().view != 4 || j >= a().playlists.len() {
        return;
    }
    pls::trocar(&mut a().playlists[j], pos, nova);
    salvar();
    build_rows();
    a().sel_row = outra;
    invalidate();
}

pub fn tecla(ctrl: bool, k: u16) -> bool {
    if ctrl && k == 'N' as u16 {
        nova(&[]);
    } else if k == VK_F2.0 && a().view == 4 {
        renomear(a().pl);
    } else if k == VK_DELETE.0 && a().view == 4 && a().sel_row >= 0 {
        tirar(a().sel_row as usize);
    } else {
        return false;
    }
    true
}

/// "Adicionar à Playlist ▸": Nova Playlist e as que existem (ids a partir de 100)
fn submenu() -> Item {
    let mut sub = vec![Item::new(tr("Nova Playlist"), 100)];
    if !a().playlists.is_empty() {
        sub.push(Item::sep());
        sub.extend(a().playlists.iter().enumerate().map(|(j, p)| Item::new(p.name.clone(), 101 + j as i32)));
    }
    Item::new(tr("Adicionar à Playlist"), 0).sub(sub)
}
fn adicionar(id: i32, files: &[String]) {
    if id == 100 {
        nova(files);
    } else if let Some(p) = a().playlists.get_mut((id - 101) as usize) {
        pls::acrescentar(p, files);
        salvar();
        if a().view == 4 {
            build_rows();
        }
        invalidate();
    }
}
fn caminhos(f: impl Fn(&Song) -> bool) -> Vec<String> {
    let mut v: Vec<&Song> = a().songs.iter().filter(|s| f(s)).collect();
    v.sort_by(|x, y| (x.album.to_lowercase(), x.track).cmp(&(y.album.to_lowercase(), y.track)));
    v.iter().map(|s| s.path.clone()).collect()
}

/// o botão direito em (x, y), em pontos; `tela` é o mesmo ponto na tela
pub fn menu(h: HWND, x: f32, y: f32, tela: POINT) {
    field_close();
    let Some(ht) = a().hits.iter().rev().find(|t| in_rect(&t.r, x, y)).copied() else { return };
    // as linhas e capas escondidas atrás da barra de cima não contam
    if matches!(ht.kind, 2..=4) && (y < a().tb || x < a().sb) {
        return;
    }
    let k = ht.arg as usize;
    match ht.kind {
        2 => {
            let Some(&si) = a().rows.get(k) else { return };
            a().sel_row = ht.arg;
            invalidate();
            let file = a().songs[si].path.clone();
            let mut items = vec![Item::new(tr("Reproduzir"), 1), Item::sep(), submenu()];
            if a().view == 4 {
                let buscando = !a().search.is_empty();
                items.push(Item::sep());
                items.push(Item::new(tr("Mover para Cima"), 2).disabled(buscando || k == 0));
                items.push(Item::new(tr("Mover para Baixo"), 3).disabled(buscando || k + 1 >= a().rows.len()));
                items.push(Item::new(tr("Remover da Playlist"), 4));
            }
            match ctxmenu::show_items(h, tela, &items) {
                1 => {
                    let r = a().rows.clone();
                    play_from(&r, k);
                }
                2 => mover(k, -1),
                3 => mover(k, 1),
                4 => tirar(k),
                id if id >= 100 => adicionar(id, &[file]),
                _ => {}
            }
        }
        3 | 4 => {
            let files = if ht.kind == 3 {
                let Some(n) = albums().get(k).cloned() else { return };
                caminhos(|s| s.album == n)
            } else {
                let Some(n) = artists().get(k).cloned() else { return };
                caminhos(|s| s.artist == n)
            };
            match ctxmenu::show_items(h, tela, &[Item::new(tr("Reproduzir"), 1), Item::sep(), submenu()]) {
                1 => {
                    let ids: Vec<usize> = files.iter().filter_map(|f| a().songs.iter().position(|s| &s.path == f)).collect();
                    if !ids.is_empty() {
                        play_from(&ids, 0);
                    }
                }
                id if id >= 100 => adicionar(id, &files),
                _ => {}
            }
        }
        31 => {
            let items = [Item::new(tr("Reproduzir"), 1), Item::sep(), Item::new(tr("Renomear"), 2), Item::new(tr("Apagar"), 3)];
            match ctxmenu::show_items(h, tela, &items) {
                1 => {
                    abrir(k);
                    let r = a().rows.clone();
                    if !r.is_empty() {
                        play_from(&r, 0);
                    }
                }
                2 => renomear(k),
                3 => apagar(k),
                _ => {}
            }
        }
        _ => {}
    }
}
