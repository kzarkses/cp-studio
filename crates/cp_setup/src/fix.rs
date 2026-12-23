//! CE QUI CHANGE D'UN PC A L'AUTRE dans des reglages, et ce qui ne voyage
//! jamais.
//!
//! - [`paths`] : les dossiers du PC d'origine deviennent ceux d'ici, sous les
//!   trois ecritures qu'on trouve (`\`, `/`, `\\`), majuscules ou non.
//! - [`secrets`] : les lignes d'un .ini qui portent un mot de passe ou une cle.
//! - [`reaper_ini`] : la carte son (celle d'origine si son pilote est la,
//!   sinon le son de Windows) et les projets qui n'existent pas ici.

/// Un dossier du PC d'origine, et le sien ici.
#[derive(Clone, Debug, PartialEq)]
pub struct Swap {
    pub from: String,
    pub to: String,
}

/// Les trois ecritures d'un chemin.
fn styles(p: &str) -> [String; 3] {
    [p.to_string(), p.replace('\\', "/"), p.replace('\\', r"\\")]
}

/// Un caractere qui continue un nom de dossier (`C:\Users\Ced` n'est pas dans
/// `C:\Users\Cedric`).
fn goes_on(b: Option<&u8>) -> bool {
    b.is_some_and(|c| c.is_ascii_alphanumeric() || *c >= 0x80 || *c == b'_' || *c == b'-')
}

/// Les remplacements, prets : le plus long d'abord.
pub struct Paths(Vec<(Vec<u8>, Vec<u8>)>);

impl Paths {
    pub fn new(swaps: &[Swap]) -> Paths {
        let mut v: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        for s in swaps.iter().filter(|s| !s.from.is_empty()) {
            for (a, b) in styles(&s.from).into_iter().zip(styles(&s.to)) {
                v.push((a.to_ascii_lowercase().into_bytes(), b.into_bytes()));
            }
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
        Paths(v)
    }

    fn at(&self, b: &[u8]) -> Option<&(Vec<u8>, Vec<u8>)> {
        self.0.iter().find(|(from, _)| {
            b.len() >= from.len()
                && b[..from.len()].eq_ignore_ascii_case(from)
                && !goes_on(b.get(from.len()))
        })
    }

    /// `b` porte-t-il un de ces chemins ?
    pub fn found(&self, b: &[u8]) -> bool {
        (1..b.len()).any(|i| b[i] == b':' && self.at(&b[i - 1..]).is_some())
    }

    /// `b` avec les chemins d'ici.
    pub fn apply(&self, b: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(b.len() + 256);
        let mut i = 0;
        while i < b.len() {
            // Tous ces chemins commencent par « X: ».
            if b.get(i + 1) == Some(&b':')
                && let Some((from, to)) = self.at(&b[i..])
            {
                out.extend_from_slice(to);
                i += from.len();
                continue;
            }
            out.push(b[i]);
            i += 1;
        }
        out
    }
}

/// Un fichier de texte (aucun octet nul dans son debut).
pub fn is_text(b: &[u8]) -> bool {
    !b[..b.len().min(8192)].contains(&0)
}

/// Une cle de .ini qui porte un secret.
fn secret(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "secret",
        "api_key",
        "apikey",
        "oauth",
        "access_token",
        "refresh_token",
        "auth_token",
        "elevenlabs_settings",
    ]
    .iter()
    .any(|w| k.contains(w))
}

/// `b` (un .ini) sans ses lignes secretes, et ces lignes : (cle, valeur).
pub fn secrets(b: &[u8]) -> (Vec<u8>, Vec<(String, Vec<u8>)>) {
    let mut out = Vec::with_capacity(b.len());
    let mut gone = Vec::new();
    for l in b.split_inclusive(|&c| c == b'\n') {
        let cut = l.iter().position(|&c| c == b'=');
        let key = cut.map(|k| String::from_utf8_lossy(&l[..k]).trim().to_string());
        match (cut, key) {
            (Some(k), Some(key)) if secret(&key) => {
                gone.push((key, l[k + 1..].trim_ascii().to_vec()));
            }
            _ => out.extend_from_slice(l),
        }
    }
    (out, gone)
}

/// Les morceaux d'une valeur secrete assez longs pour etre reconnus ailleurs.
pub fn needles(value: &[u8]) -> Vec<Vec<u8>> {
    value
        .split(|c| !(c.is_ascii_alphanumeric() || *c == b'_' || *c == b'-'))
        .filter(|w| w.len() >= 20 && w.iter().any(u8::is_ascii_digit))
        .map(<[u8]>::to_vec)
        .collect()
}

/// `n` est-il dans `b` ?
pub fn contains(b: &[u8], n: &[u8]) -> bool {
    let Some(&first) = n.first() else {
        return false;
    };
    let mut at = 0;
    while let Some(k) = b[at..].iter().position(|&c| c == first) {
        if b[at + k..].starts_with(n) {
            return true;
        }
        at += k + 1;
    }
    false
}

/// Le reaper.ini d'ici : `asio` dit si un pilote est installe, `there` si un
/// projet existe. Sans le pilote d'origine, REAPER prend le son de Windows et
/// ses appareils par defaut.
pub fn reaper_ini(s: &str, asio: impl Fn(&str) -> bool, there: impl Fn(&str) -> bool) -> String {
    let key = |l: &str| {
        l.split_once('=')
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
    };
    let audio = |f: &mut dyn FnMut(&str)| {
        let mut on = false;
        for l in s.lines() {
            if l.starts_with('[') {
                on = l.trim().eq_ignore_ascii_case("[audioconfig]");
            } else if on {
                f(l);
            }
        }
    };
    let (mut mode, mut driver) = (String::new(), String::new());
    audio(&mut |l| match key(l) {
        Some((k, v)) if k == "mode" => mode = v,
        Some((k, v)) if k == "asio_driver_name" => driver = v.trim_matches('"').to_string(),
        _ => {}
    });
    let lost = mode == ASIO && !asio(&driver);
    let mut out = String::with_capacity(s.len());
    let mut on = false;
    for l in s.split_inclusive('\n') {
        if l.starts_with('[') {
            on = l.trim().eq_ignore_ascii_case("[audioconfig]");
        }
        let Some((k, v)) = key(l) else {
            out.push_str(l);
            continue;
        };
        if on && k == "mode" && lost {
            let end = if l.ends_with("\r\n") { "\r\n" } else { "\n" };
            out.push_str(&format!("mode={WASAPI}{end}"));
            continue;
        }
        // Les appareils de Windows portent les noms de l'autre PC.
        let device = on
            && ["wasapi_dev", "wasapi_driver", "waveout_d", "dsound_dev"]
                .iter()
                .any(|p| k.starts_with(p));
        let project = !on
            && (numbered(&k, "projecttab") || numbered(&k, "recent") || k == "lastproject")
            && !v.is_empty()
            && !there(&v);
        if !device && !project {
            out.push_str(l);
        }
    }
    out
}

fn numbered(k: &str, name: &str) -> bool {
    k.strip_prefix(name)
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// Les modes audio de REAPER (`[audioconfig] mode`).
const ASIO: &str = "3";
const WASAPI: &str = "5";

#[cfg(test)]
mod tests {
    use super::*;

    fn swaps() -> Paths {
        Paths::new(&[
            Swap {
                from: r"C:\Users\Ana".into(),
                to: r"D:\Gens\Zoé".into(),
            },
            Swap {
                from: r"C:\Users\Ana\AppData\Roaming\REAPER".into(),
                to: r"D:\Gens\Zoé\CP".into(),
            },
        ])
    }

    fn fixed(s: &str) -> String {
        String::from_utf8(swaps().apply(s.as_bytes())).unwrap()
    }

    #[test]
    fn a_path_changes_in_each_of_its_writings() {
        assert_eq!(
            fixed(r"a=C:\Users\Ana\AppData\Roaming\REAPER\Scripts;b"),
            r"a=D:\Gens\Zoé\CP\Scripts;b"
        );
        assert_eq!(
            fixed("c:/users/ana/appdata/roaming/reaper/x C:/Users/ANA/y"),
            "D:/Gens/Zoé/CP/x D:/Gens/Zoé/y"
        );
        assert_eq!(
            fixed(r#""C:\\Users\\Ana\\Music""#),
            r#""D:\\Gens\\Zoé\\Music""#
        );
        // Un autre dossier qui commence pareil n'est pas touche.
        for s in [
            r"C:\Users\Anais\x",
            r"C:\Users\Ana2",
            "rien: du tout",
            "C:",
            "",
        ] {
            assert_eq!(fixed(s), s);
            assert!(!swaps().found(s.as_bytes()), "{s}");
        }
        assert!(swaps().found(br"C:\Users\Ana"));
        assert!(swaps().found(br"x=c:/users/ana/y"));
        assert_eq!(fixed("é C:\\Users\\Ana"), "é D:\\Gens\\Zoé");
    }

    #[test]
    fn a_password_never_travels() {
        let ini = b"[a]\r\nvolume=2\r\nobs_password=hunter2\r\nFS_OAuth_client_SECRET = abc\r\n[b]\r\nz=1\r\n";
        let (out, gone) = secrets(ini);
        assert_eq!(out, b"[a]\r\nvolume=2\r\n[b]\r\nz=1\r\n");
        let names: Vec<&str> = gone.iter().map(|g| g.0.as_str()).collect();
        assert_eq!(names, ["obs_password", "FS_OAuth_client_SECRET"]);
        assert_eq!(gone[0].1, b"hunter2");
        // Un morceau assez long d'une cle se reconnait dans un autre fichier.
        let n = needles(br#"{"key":"sk_0123456789abcdef0123","voice":"Rachel"}"#);
        assert_eq!(n, vec![b"sk_0123456789abcdef0123".to_vec()]);
        assert!(contains(b"xx sk_ sk_0123456789abcdef0123 yy", &n[0]));
        assert!(!contains(b"xx sk_0123456789abcdef012", &n[0]));
    }

    #[test]
    fn the_sound_card_follows_only_where_its_driver_is() {
        let ini = "[audioconfig]\r\nmode=3\r\nasio_driver_name=\"Boite\"\r\nwasapi_driver_out=\"HP\"\r\nwasapi_bs=512\r\n[reaper]\r\nmode=3\r\nrecent01=D:\\a.rpp\r\nrecent02=D:\\b.rpp\r\nrecentfx=4\r\nprojecttab1=D:\\b.rpp\r\n";
        let there = |p: &str| p == "D:\\a.rpp";
        let same = reaper_ini(ini, |d| d == "Boite", there);
        assert_eq!(
            same,
            "[audioconfig]\r\nmode=3\r\nasio_driver_name=\"Boite\"\r\nwasapi_bs=512\r\n[reaper]\r\nmode=3\r\nrecent01=D:\\a.rpp\r\nrecentfx=4\r\n"
        );
        let other = reaper_ini(ini, |_| false, there);
        assert_eq!(other, same.replacen("mode=3", &format!("mode={WASAPI}"), 1));
    }

    #[test]
    fn binary_is_left_alone() {
        assert!(is_text(b"abc"));
        assert!(!is_text(b"PK\0\x01"));
    }
}
