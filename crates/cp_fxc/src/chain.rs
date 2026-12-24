//! La chaine d'effets d'une piste telle que REAPER la range : le bloc
//! `<FXCHAIN` d'un chunk de piste (`<MASTERFXLIST` dans le projet pour la
//! maitre). La lire, la remplacer, renouveler ses identifiants.
//!
//! Un preset garde ce bloc tel quel : chaque effet avec son etat entier
//! (`<JS` et ses donnees `<JS_SER` -- les patterns du sequenceur --, l'etat
//! d'un VST), son contournement, ses liens de parametres (`<PROGRAMENV`,
//! qui nomment l'effet source par sa PLACE), l'ordre. C'est le seul rappel
//! exact : refaire chaque effet par son nom perd l'ordre et les donnees des
//! JSFX.

/// Les blocs de chaine d'effets d'une piste (pas `<FXCHAIN_REC`, la chaine
/// d'entree).
const TAGS: [&str; 2] = ["<FXCHAIN", "<MASTERFXLIST"];

fn first_word(l: &str) -> &str {
    l.split_whitespace().next().unwrap_or("")
}

fn opens(l: &str) -> bool {
    l.trim_start().starts_with('<')
}

fn closes(l: &str) -> bool {
    l.trim() == ">"
}

/// Les lignes d'ouverture et de fermeture du bloc de chaine, enfant direct
/// de `<TRACK`.
fn block(lines: &[&str]) -> Option<(usize, usize)> {
    let mut depth = 0usize;
    let mut start = None;
    for (i, l) in lines.iter().enumerate() {
        if opens(l) {
            depth += 1;
            if depth == 2 && start.is_none() && TAGS.contains(&first_word(l)) {
                start = Some(i);
            }
        } else if closes(l) {
            if depth == 2 {
                if let Some(s) = start {
                    return Some((s, i));
                }
            }
            depth = depth.saturating_sub(1);
        }
    }
    None
}

/// Une ligne gardee : sans retrait ; la fenetre de chaine et les fenetres
/// flottantes ne s'ouvriront pas au rappel.
fn keep(l: &str) -> String {
    let l = l.trim_start();
    match first_word(l) {
        "SHOW" => "SHOW 0".to_string(),
        "FLOAT" => format!("FLOATPOS{}", &l["FLOAT".len()..]),
        _ => l.to_string(),
    }
}

/// Le contenu du bloc de chaine d'un chunk de piste (vide : aucun effet).
pub fn chain_lines(chunk: &str) -> Vec<String> {
    let lines: Vec<&str> = chunk.lines().collect();
    match block(&lines) {
        Some((s, e)) => without_tap(lines[s + 1..e].iter().map(|l| keep(l)).collect()),
        None => Vec::new(),
    }
}

/// La prise de Scope (`cp_sys::fxtap`), au bout de la chaine le temps qu'on
/// regarde la piste : un preset ne l'emporte jamais.
const TAP_FILE: &str = "cp_scope_tap.jsfx";

fn without_tap(mut inner: Vec<String>) -> Vec<String> {
    while let Some(&s) = starts(&inner).last() {
        let head = inner.get(s + 1).map_or("", String::as_str);
        if first_word(head) != "<JS" || !head.contains(TAP_FILE) {
            break;
        }
        inner.truncate(s);
    }
    inner
}

/// Le chunk de piste avec cette chaine a la place de la sienne. Une piste
/// sans effet n'a pas de bloc : il se pose avant la fin de `<TRACK`.
pub fn with_chain(chunk: &str, inner: &[String]) -> String {
    let lines: Vec<&str> = chunk.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len() + inner.len() + 2);
    match block(&lines) {
        Some((s, e)) => {
            out.extend(lines[..=s].iter().map(|l| l.to_string()));
            out.extend(inner.iter().cloned());
            out.extend(lines[e..].iter().map(|l| l.to_string()));
        }
        None => {
            let Some(end) = lines.iter().rposition(|l| closes(l)) else {
                return chunk.to_string();
            };
            if inner.is_empty() {
                return chunk.to_string();
            }
            out.extend(lines[..end].iter().map(|l| l.to_string()));
            out.push("<FXCHAIN".to_string());
            out.extend(inner.iter().cloned());
            out.push(">".to_string());
            out.extend(lines[end..].iter().map(|l| l.to_string()));
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// Le rang de la ligne ou commence chaque effet (`BYPASS`, hors de tout
/// bloc).
fn starts(inner: &[String]) -> Vec<usize> {
    let mut depth = 0usize;
    let mut out = Vec::new();
    for (i, l) in inner.iter().enumerate() {
        if opens(l) {
            depth += 1;
        } else if closes(l) {
            depth = depth.saturating_sub(1);
        } else if depth == 0 && first_word(l) == "BYPASS" {
            out.push(i);
        }
    }
    out
}

/// Les lignes d'un effet JSFX de la chaine (`file` : son fichier), tel qu'il
/// est : son etat, son identifiant. Ses liens restent (`<PROGRAMENV`, qui
/// nomment des effets de CETTE chaine).
pub fn effect(inner: &[String], file: &str) -> Option<Vec<String>> {
    let at = starts(inner);
    let k = at.iter().enumerate().find_map(|(k, &s)| {
        let head = inner.get(s + 1)?;
        (first_word(head) == "<JS" && head.contains(file)).then_some(k)
    })?;
    let end = at.get(k + 1).copied().unwrap_or(inner.len());
    let mut out = Vec::new();
    let mut inside = 0usize;
    for l in &inner[at[k]..end] {
        if inside > 0 || first_word(l) == "<PROGRAMENV" {
            inside = (inside + opens(l) as usize).saturating_sub(closes(l) as usize);
            continue;
        }
        out.push(l.clone());
    }
    Some(out)
}

/// La chaine avec cet effet en tete : les liens des autres nomment leur
/// source par sa place, qui avance d'un rang.
pub fn put_first(inner: &[String], effect: &[String]) -> Vec<String> {
    let at = starts(inner).first().copied().unwrap_or(inner.len());
    let mut out = inner[..at].to_vec();
    out.extend_from_slice(effect);
    out.extend(inner[at..].iter().map(|l| moved(l, 1)));
    out
}

/// Un lien (`PLINK echelle place:ecart curseur decalage`) dont la source a
/// avance de `by` places ; l'ecart entre les deux effets ne change pas. Un
/// lien MIDI (place negative) reste.
fn moved(l: &str, by: i64) -> String {
    if first_word(l) != "PLINK" {
        return l.to_string();
    }
    let mut w: Vec<String> = l.split(' ').map(str::to_string).collect();
    if let Some(p) = w.get_mut(2) {
        let (a, rest) = match p.split_once(':') {
            Some((a, b)) => (a.to_string(), format!(":{b}")),
            None => (p.clone(), String::new()),
        };
        if let Some(n) = a.parse::<i64>().ok().filter(|n| *n >= 0) {
            *p = format!("{}{rest}", n + by);
        }
    }
    w.join(" ")
}

/// Les identifiants des effets (`FXID {...}`), dans l'ordre de la chaine.
pub fn fx_ids(inner: &[String]) -> Vec<String> {
    inner
        .iter()
        .filter(|l| first_word(l) == "FXID")
        .filter_map(|l| l.split_whitespace().nth(1).map(str::to_string))
        .collect()
}

/// Donne a chaque effet un identifiant neuf (deux pistes ne partagent
/// jamais un effet) ; rend (ancien, neuf) pour recaler ce qui les nomme.
pub fn renew_ids(inner: &mut [String], mut fresh: impl FnMut() -> String) -> Vec<(String, String)> {
    let mut map = Vec::new();
    for l in inner.iter_mut() {
        if first_word(l) != "FXID" {
            continue;
        }
        let Some(old) = l.split_whitespace().nth(1).map(str::to_string) else {
            continue;
        };
        let new = fresh();
        *l = format!("FXID {new}");
        map.push((old, new));
    }
    map
}

/// Les donnees `@serialize` d'un JSFX de la chaine (le bloc `<JS_SER` en
/// base 64, entre le bloc de l'effet et son `FXID`), trouve par son
/// identifiant. `None` : pas d'effet de ce nom, ou rien de range.
pub fn js_ser(inner: &[String], guid: &str) -> Option<Vec<u8>> {
    let at = inner
        .iter()
        .position(|l| first_word(l) == "FXID" && l.split_whitespace().nth(1) == Some(guid))?;
    // Les lignes de cet effet : depuis le `FXID` d'avant (exclu).
    let from = inner[..at]
        .iter()
        .rposition(|l| first_word(l) == "FXID")
        .map_or(0, |i| i + 1);
    let lines = &inner[from..at];
    let s = lines.iter().position(|l| first_word(l) == "<JS_SER")?;
    let mut text = String::new();
    for l in &lines[s + 1..] {
        if closes(l) {
            break;
        }
        text.push_str(l.trim());
    }
    base64(&text)
}

/// Le base 64 standard (`A-Z a-z 0-9 + /`, `=` de remplissage, blancs
/// ignores). `None` : un signe etranger.
pub fn base64(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a') as u32 + 26,
            b'0'..=b'9' => (c - b'0') as u32 + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        if c.is_ascii_whitespace() {
            continue;
        }
        if c == b'=' {
            break;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Le texte avec chaque ancien identifiant remplace par le neuf.
pub fn remap(s: &str, map: &[(String, String)]) -> String {
    let mut s = s.to_string();
    for (old, new) in map {
        if !old.is_empty() && s.contains(old.as_str()) {
            s = s.replace(old.as_str(), new);
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRACK: &str = "<TRACK {T}
NAME Lead
<FXCHAIN_REC
SHOW 0
BYPASS 0 0 0
<JS rec.jsfx \"\"
>
FXID {R}
>
<FXCHAIN
WNDRECT 1 2 3 4
SHOW 2
LASTSEL 1
DOCKED 0
BYPASS 0 0 0
<JS \"FX Constellation - Sequencer.jsfx\" \"\"
1 1 0 2
>
<JS_SER
AAAA
>
FLOATPOS 0 0 505 1392
FXID {A}
WAK 0 0
BYPASS 1 0 0
<VST \"VST3: Delay\" Delay.vst3 0 \"\" 1{X} \"\"
  ZZZZ
>
FLOAT 10 20 30 40
FXID {B}
<PROGRAMENV 1:1 0 \"Shift\"
PARAMBASE 0.5
PLINK -0.2 0:1 3 -0.5 \"\"
>
WAK 0 0
>
<ITEM
POSITION 0
<SOURCE WAVE
FILE \"a.wav\"
>
>
>
";

    /// La prise de Scope au bout de la chaine : ni un preset ni une relecture
    /// ne la voient ; ailleurs, rien ne bouge.
    #[test]
    fn the_scope_tap_is_never_captured() {
        let tap = "BYPASS 0 0 0\n<JS CP_Studio/cp_scope_tap.jsfx \"\"\n8123456 - - -\n>\n\
                   FLOATPOS 0 0 0 0\nFXID {TAP}\nWAK 0 0\n";
        let end = ">\nWAK 0 0\n>\n<ITEM";
        assert_eq!(TRACK.matches(end).count(), 1);
        let one = TRACK.replace(end, &format!(">\nWAK 0 0\n{tap}>\n<ITEM"));
        let two = TRACK.replace(end, &format!(">\nWAK 0 0\n{tap}{tap}>\n<ITEM"));
        assert!(one.contains("{TAP}"));
        assert_eq!(chain_lines(&one), chain_lines(TRACK));
        assert_eq!(chain_lines(&two), chain_lines(TRACK));
        let alone = format!("<TRACK {{T}}\n<FXCHAIN\nSHOW 0\n{tap}>\n>\n");
        assert_eq!(chain_lines(&alone), ["SHOW 0"]);
        assert!(fx_ids(&chain_lines(&alone)).is_empty());
    }

    /// Un son d'usine garde le sequenceur de la piste : il passe en tete, tel
    /// quel, sans ses liens ; ceux des autres suivent leur source.
    #[test]
    fn an_effect_moves_to_the_head_of_another_chain() {
        let from = chain_lines(TRACK);
        let seq = effect(&from, "FX Constellation - Sequencer.jsfx").unwrap();
        assert_eq!(seq.first().map(String::as_str), Some("BYPASS 0 0 0"));
        assert!(seq.contains(&"AAAA".to_string()) && seq.contains(&"FXID {A}".to_string()));
        assert!(!seq.iter().any(|l| l.contains("Delay")));
        assert!(effect(&from, "Nothing.jsfx").is_none());

        let to = put_first(&from, &seq);
        assert_eq!(fx_ids(&to), ["{A}", "{A}", "{B}"]);
        assert_eq!(to[0], "WNDRECT 1 2 3 4");
        // B etait mene par l'effet 0 (un rang plus haut) : il est au rang 1.
        assert!(to.contains(&"PLINK -0.2 1:1 3 -0.5 \"\"".to_string()));
        assert_eq!(put_first(&[], &seq), seq);

        // Les liens de l'effet repris restent la-bas.
        let linked: Vec<String> = [
            "BYPASS 0 0 0",
            "<JS S.jsfx \"\"",
            "1",
            ">",
            "FXID {S}",
            "<PROGRAMENV 3 0 \"Rate\"",
            "PLINK 1 2:2 0 0 \"\"",
            ">",
            "WAK 0 0",
        ]
        .map(String::from)
        .to_vec();
        let s = effect(&linked, "S.jsfx").unwrap();
        assert_eq!(s.len(), 6);
        assert_eq!(s.last().map(String::as_str), Some("WAK 0 0"));
        assert_eq!(
            moved("PLINK 1 -100:0 11 0 \"\"", 1),
            "PLINK 1 -100:0 11 0 \"\""
        );
    }

    #[test]
    fn the_chain_is_read_whole_and_nothing_else() {
        let c = chain_lines(TRACK);
        assert_eq!(c.first().map(String::as_str), Some("WNDRECT 1 2 3 4"));
        assert_eq!(c.last().map(String::as_str), Some("WAK 0 0"));
        assert!(
            c.contains(&"SHOW 0".to_string()),
            "no chain window at recall"
        );
        assert!(
            c.contains(&"FLOATPOS 10 20 30 40".to_string()),
            "no floating window"
        );
        assert!(c.contains(&"ZZZZ".to_string()));
        assert!(c.iter().any(|l| l.starts_with("PLINK")));
        assert!(
            !c.iter().any(|l| l.contains("rec.jsfx")),
            "not the input chain"
        );
        assert!(!c.iter().any(|l| l.contains("a.wav")), "not the items");
        assert_eq!(fx_ids(&c), vec!["{A}".to_string(), "{B}".to_string()]);
    }

    #[test]
    fn a_chain_replaces_the_other_and_keeps_the_track() {
        let new = vec![
            "BYPASS 0 0 0".to_string(),
            "<JS x.jsfx \"\"".into(),
            ">".into(),
            "FXID {N}".into(),
        ];
        let out = with_chain(TRACK, &new);
        assert_eq!(chain_lines(&out), new);
        assert!(out.contains("FILE \"a.wav\""), "items stay");
        assert!(out.contains("rec.jsfx"), "input chain stays");
        assert!(!out.contains("{A}"));
        assert_eq!(out.matches("<FXCHAIN\n").count(), 1);
    }

    #[test]
    fn a_track_without_effects_gets_a_chain() {
        let bare = "<TRACK {T}\nNAME x\n<ITEM\nPOSITION 0\n>\n>\n";
        let new = vec!["BYPASS 0 0 0".to_string(), "FXID {N}".into()];
        let out = with_chain(bare, &new);
        assert_eq!(chain_lines(&out), new);
        assert!(out.ends_with(">\n"));
        assert!(out.contains("POSITION 0"));
        assert_eq!(with_chain(bare, &[]), bare);
    }

    #[test]
    fn base64_decodes_like_the_standard() {
        assert_eq!(base64("").unwrap(), b"");
        assert_eq!(base64("Zg==").unwrap(), b"f");
        assert_eq!(base64("Zm8=").unwrap(), b"fo");
        assert_eq!(base64("Zm9v").unwrap(), b"foo");
        assert_eq!(base64("Zm9v\nYmFy").unwrap(), b"foobar");
        assert_eq!(base64("AAAAgD8=").unwrap(), [0, 0, 0, 128, 63]);
        assert!(base64("Zm9v!").is_none());
    }

    #[test]
    fn the_serialized_data_of_a_jsfx_is_found_by_its_id() {
        let c = chain_lines(TRACK);
        // « AAAA » : trois octets nuls.
        assert_eq!(js_ser(&c, "{A}").unwrap(), vec![0, 0, 0]);
        // Le VST n'a rien de range, un identifiant inconnu non plus.
        assert!(js_ser(&c, "{B}").is_none());
        assert!(js_ser(&c, "{Z}").is_none());
    }

    #[test]
    fn the_master_chain_reads_too() {
        let m = "<TRACK\n<MASTERFXLIST\nSHOW 1\nBYPASS 0 0 0\nFXID {M}\n>\n>\n";
        assert_eq!(fx_ids(&chain_lines(m)), vec!["{M}".to_string()]);
    }

    #[test]
    fn fresh_ids_follow_everything_that_names_them() {
        let mut c = chain_lines(TRACK);
        let mut n = 0;
        let map = renew_ids(&mut c, || {
            n += 1;
            format!("{{NEW{n}}}")
        });
        assert_eq!(fx_ids(&c), vec!["{NEW1}".to_string(), "{NEW2}".to_string()]);
        let state = "p {A}#0 sel=1\np {B}#3 sel=1\ndetached {B}";
        assert_eq!(
            remap(state, &map),
            "p {NEW1}#0 sel=1\np {NEW2}#3 sel=1\ndetached {NEW2}"
        );
    }
}
