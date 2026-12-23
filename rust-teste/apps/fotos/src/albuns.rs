//! Álbuns como os do Fotos do Mac: a seção da barra lateral, adicionar e tirar fotos, e o nome editado no lugar. As
//! listas ficam em %APPDATA%\Shell (comum::listas); apagar um álbum não apaga foto nenhuma.

use comum::ctxmenu::{self, Item};
use comum::listas as ls;

use super::*;

pub const ARQUIVO: &str = "fotos-albuns.txt";
/// a vista de um álbum (as cinco primeiras são as fixas)
pub const VISTA: i32 = 5;
const LINHA: f32 = 32.0;

fn salvar() {
    ls::salvar(ARQUIVO, &a().albuns);
}
/// onde começa o título "Álbuns", nos dois desenhos da barra lateral
fn topo() -> f32 {
    if bar() > 0.0 {
        320.0
    } else {
        294.0
    }
}
fn area(altura: f32) -> RectF {
    rf(0.0, topo() + 22.0, a().sb, altura - 6.0)
}
fn linha(j: usize) -> RectF {
    let y = topo() + 24.0 + j as f32 * LINHA - a().side_scroll;
    rf(10.0, y, a().sb - 10.0, y + LINHA)
}
fn rolagem_max(altura: f32) -> f32 {
    let ar = area(altura);
    (a().albuns.len() as f32 * LINHA + 2.0 - (ar.bottom - ar.top)).max(0.0)
}
pub fn rolar(d: f32) {
    field_close();
    a().side_scroll = (a().side_scroll + d).clamp(0.0, rolagem_max(size().height));
    invalidate();
}

/// o título, o + e os álbuns; os retângulos vão para `gh` (20: novo; 21: o álbum)
pub fn pintar_lateral(altura: f32, dark: bool, text_c: Cor, gray: Cor, accent: Cor) {
    let t = topo();
    text(&tr("Álbuns"), tf("sec"), rf(16.0, t, a().sb - 34.0, t + 18.0), gray);
    let mais = rf(a().sb - 34.0, t - 3.0, a().sb - 12.0, t + 19.0);
    glyph("\u{E710}", mais, gray);
    a().gh.push((20, 0, mais));
    let ar = area(altura);
    a().side_scroll = a().side_scroll.clamp(0.0, rolagem_max(altura));
    push_clip(ar);
    for j in 0..a().albuns.len() {
        let r = linha(j);
        if r.bottom < ar.top || r.top > ar.bottom {
            continue;
        }
        let on = a().view == VISTA && a().album == j;
        if on {
            fill(r, if dark { rgb(255, 255, 255, 0.10) } else { rgb(0, 0, 0, 0.07) }, 9.0);
        }
        glyph("\u{E8B7}", rf(26.0, r.top, 48.0, r.bottom), accent);
        let nome = a().albuns[j].name.clone();
        text(&nome, tf(if on { "sideb" } else { "side" }), rf(55.0, r.top, r.right - 6.0, r.bottom), text_c);
        a().gh.push((21, j as i32, rf(r.left, r.top.max(ar.top), r.right, r.bottom.min(ar.bottom))));
    }
    pop_clip();
}

/// o nome da vista aberta, para o título
pub fn titulo() -> String {
    if a().view == VISTA {
        a().albuns.get(a().album).map(|p| p.name.clone()).unwrap_or_default()
    } else if a().view == RECORTE {
        a().recorte.0.clone()
    } else {
        tr(NAMES[a().view as usize])
    }
}
/// os caminhos do álbum aberto, em minúsculas (o Windows não diferencia)
pub fn do_aberto() -> BTreeSet<String> {
    a().albuns.get(a().album).map(|p| p.files.iter().map(|f| f.to_lowercase()).collect()).unwrap_or_default()
}

fn mostrar_vista() {
    a().sel = -1;
    a().multi.clear();
    filter();
    a().scroll = scroll_start();
    invalidate();
}
pub fn abrir(j: usize) {
    if j < a().albuns.len() {
        a().view = VISTA;
        a().album = j;
        a().search.clear();
        mostrar_vista();
    }
}
/// um álbum novo (com as fotos dadas) e o nome pronto para digitar. Sem fotos, abre o álbum
pub fn novo(files: &[String]) {
    field_close();
    let mut p = ls::Lista { name: ls::nome_livre(&a().albuns, &tr("Álbum Sem Título"), None), files: Vec::new() };
    ls::acrescentar(&mut p, files);
    a().albuns.push(p);
    salvar();
    let j = a().albuns.len() - 1;
    a().side_scroll = rolagem_max(size().height);
    if a().sb_hidden {
        sidebar_toggle();
    }
    if files.is_empty() {
        abrir(j);
    }
    invalidate();
    renomear(j);
}
pub fn renomear(j: usize) {
    let Some(nome) = a().albuns.get(j).map(|p| p.name.clone()) else { return };
    let r = linha(j);
    field_open(rf(55.0, r.top + 6.0, r.right - 4.0, r.bottom - 6.0), &nome, 13.0, false, move |t, key| {
        if key != VK_ESCAPE.0 as i32 && !t.trim().is_empty() && j < a().albuns.len() {
            let n = ls::nome_livre(&a().albuns, &t, Some(j));
            a().albuns[j].name = n;
            salvar();
            invalidate();
        }
    });
}
fn apagar(j: usize) {
    let Some(nome) = a().albuns.get(j).map(|p| p.name.clone()) else { return };
    if message_box(&tr("Apagar este álbum? As fotos continuam na biblioteca."), &nome, MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
        return;
    }
    a().albuns.remove(j);
    salvar();
    if a().view == VISTA && a().album == j {
        a().view = 0;
        mostrar_vista();
    } else if a().view == VISTA && a().album > j {
        a().album -= 1;
    }
    invalidate();
}
/// tira as fotos escolhidas do álbum aberto (elas continuam no disco)
pub fn tirar(files: &[String]) {
    let j = a().album;
    if a().view != VISTA || j >= a().albuns.len() {
        return;
    }
    let fora: BTreeSet<String> = files.iter().map(|f| f.to_lowercase()).collect();
    a().albuns[j].files.retain(|f| !fora.contains(&f.to_lowercase()));
    salvar();
    a().sel = -1;
    a().multi.clear();
    filter();
    invalidate();
}

/// "Adicionar ao Álbum ▸": Novo Álbum e os que existem (ids a partir de 100)
pub fn submenu() -> Item {
    let mut sub = vec![Item::new(tr("Novo Álbum"), 100)];
    if !a().albuns.is_empty() {
        sub.push(Item::sep());
        sub.extend(a().albuns.iter().enumerate().map(|(j, p)| Item::new(p.name.clone(), 101 + j as i32)));
    }
    Item::new(tr("Adicionar ao Álbum"), 0).sub(sub)
}
pub fn adicionar(id: i32, files: &[String]) {
    if id == 100 {
        novo(files);
    } else if let Some(p) = a().albuns.get_mut((id - 101) as usize) {
        ls::acrescentar(p, files);
        salvar();
        if a().view == VISTA {
            filter();
        }
        invalidate();
    }
}

/// o menu do botão direito num álbum da barra lateral
pub fn menu(h: HWND, j: usize, tela: POINT) {
    field_close();
    let items = [Item::new(tr("Abrir"), 1), Item::sep(), Item::new(tr("Renomear"), 2), Item::new(tr("Apagar"), 3)];
    match ctxmenu::show_items(h, tela, &items) {
        1 => abrir(j),
        2 => renomear(j),
        3 => apagar(j),
        _ => {}
    }
}
