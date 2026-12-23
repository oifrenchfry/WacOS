//! As playlists: um arquivo de texto em %APPDATA%\Shell, com "#playlist Nome" seguido do caminho de cada música, na
//! ordem. Só contas e o arquivo: a tela está no main.rs.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    pub name: String,
    pub files: Vec<String>,
}

const MARCA: &str = "#playlist ";

pub fn ler(texto: &str) -> Vec<Playlist> {
    let mut v: Vec<Playlist> = Vec::new();
    for l in texto.trim_start_matches('\u{feff}').lines() {
        if let Some(n) = l.strip_prefix(MARCA) {
            v.push(Playlist { name: n.trim().to_string(), files: Vec::new() });
        } else if let Some(p) = v.last_mut() {
            if !l.trim().is_empty() {
                p.files.push(l.to_string());
            }
        }
    }
    v
}
pub fn escrever(v: &[Playlist]) -> String {
    let mut s = String::new();
    for p in v {
        s += MARCA;
        s += &p.name;
        s.push('\n');
        for f in &p.files {
            s += f;
            s.push('\n');
        }
    }
    s
}
/// o nome sem quebras de linha e sem repetir o de outra playlist ("Nome", "Nome 2"…); `menos` é a que está sendo
/// renomeada
pub fn nome_livre(v: &[Playlist], nome: &str, menos: Option<usize>) -> String {
    let base: String = nome.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string();
    let existe = |n: &str| v.iter().enumerate().any(|(i, p)| Some(i) != menos && p.name.to_lowercase() == n.to_lowercase());
    let mut n = base.clone();
    let mut k = 2;
    while existe(&n) {
        n = format!("{base} {k}");
        k += 1;
    }
    n
}
/// acrescenta no fim o que ainda não está na playlist (o Windows não diferencia maiúsculas nos caminhos)
pub fn acrescentar(p: &mut Playlist, files: &[String]) {
    for f in files {
        if !p.files.iter().any(|x| x.to_lowercase() == f.to_lowercase()) {
            p.files.push(f.clone());
        }
    }
}
/// troca a música `i` com a de cima (d = -1) ou a de baixo (d = 1); devolve onde ela ficou
pub fn mover(p: &mut Playlist, i: usize, d: i32) -> usize {
    let j = i as i32 + d;
    if i >= p.files.len() || j < 0 || j as usize >= p.files.len() {
        return i;
    }
    p.files.swap(i, j as usize);
    j as usize
}

fn arquivo() -> std::path::PathBuf {
    comum::util::data_path("musica-playlists.txt")
}
pub fn carregar() -> Vec<Playlist> {
    std::fs::read_to_string(arquivo()).map(|t| ler(&t)).unwrap_or_default()
}
/// grava num arquivo ao lado e troca: uma queda no meio não apaga as playlists
pub fn salvar(v: &[Playlist]) {
    let p = arquivo();
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, escrever(v)).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pl(n: &str, f: &[&str]) -> Playlist {
        Playlist { name: n.into(), files: f.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn vai_e_volta() {
        let v = vec![pl("Manhã", &["C:\\Música\\a.mp3", "C:\\Música\\#b.mp3"]), pl("Vazia", &[])];
        assert_eq!(ler(&escrever(&v)), v);
        assert_eq!(ler("\u{feff}lixo antes\r\n#playlist X\r\n\r\nC:\\a.mp3\r\n"), vec![pl("X", &["C:\\a.mp3"])]);
    }

    #[test]
    fn nomes_sem_repetir() {
        let v = vec![pl("Festa", &[]), pl("Festa 2", &[])];
        assert_eq!(nome_livre(&v, "festa", None), "festa 3");
        assert_eq!(nome_livre(&v, " Festa ", Some(0)), "Festa");
        assert_eq!(nome_livre(&v, "a\nb", None), "ab");
    }

    #[test]
    fn acrescenta_e_move() {
        let mut p = pl("P", &["C:\\a.mp3"]);
        acrescentar(&mut p, &["c:\\A.MP3".into(), "C:\\b.mp3".into(), "C:\\c.mp3".into()]);
        assert_eq!(p.files, ["C:\\a.mp3", "C:\\b.mp3", "C:\\c.mp3"]);
        assert_eq!(mover(&mut p, 2, -1), 1);
        assert_eq!(p.files[1], "C:\\c.mp3");
        assert_eq!(mover(&mut p, 0, -1), 0);
        assert_eq!(mover(&mut p, 2, 1), 2);
    }
}
