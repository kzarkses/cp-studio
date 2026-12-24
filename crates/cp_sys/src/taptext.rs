//! La prise de Scope dans le TEXTE d'une piste (son « state chunk »), pur.
//!
//! Pourquoi le texte : `TrackFX_AddByName`, `TrackFX_CopyToTrack` et
//! `TrackFX_Delete` posent chacun un pas d'annulation, que rien n'empeche (ni
//! un bloc, ni ses drapeaux ; mesure dans REAPER 7.75). Rendre a la piste son
//! propre texte, une prise en plus, n'en pose aucun, garde « Refaire », et
//! REAPER y reconnait chaque effet (`FXID`), item et enveloppe : rien n'est
//! recharge, aucun bloc d'audio ne manque.
//!
//! Un effet qui TOURNE est rendu vide de son contenu : REAPER garde alors le
//! sien sans le relire (un gros instrument rechargerait ses sons). Un effet
//! hors ligne ou manquant n'a que ce texte : il est rendu en entier, sinon ses
//! reglages seraient perdus. [`kept`] le verifie apres coup.

/// Le fichier de la prise, tel que le texte le nomme.
pub const FILE: &str = "CP_Studio/cp_scope_tap.jsfx";

/// Un texte de piste, decoupe autour de ses effets.
struct Cut<'a> {
    before: Vec<&'a str>,
    /// Les lignes de la chaine avant son premier effet.
    head: Vec<&'a str>,
    fx: Vec<Vec<&'a str>>,
    /// A partir de la ligne qui ferme la chaine.
    after: Vec<&'a str>,
}

/// Le nom du bloc qu'ouvre cette ligne.
fn opens(line: &str) -> Option<&str> {
    let l = line.trim_start().strip_prefix('<')?;
    Some(l.split_whitespace().next().unwrap_or(""))
}

fn closes(line: &str) -> bool {
    line.trim_start().starts_with('>')
}

/// `None` : pas un texte de piste entier, on n'y touche pas.
fn cut(text: &str) -> Option<Cut<'_>> {
    let mut c = Cut {
        before: Vec::new(),
        head: Vec::new(),
        fx: Vec::new(),
        after: Vec::new(),
    };
    let lines: Vec<&str> = text.trim_end().split('\n').collect();
    if opens(lines.first()?) != Some("TRACK") {
        return None;
    }
    let (mut depth, mut place) = (0usize, 0);
    for (i, &l) in lines.iter().enumerate() {
        let chain = opens(l) == Some("FXCHAIN") && depth == 1;
        if chain && place != 0 {
            return None;
        }
        if closes(l) {
            depth = depth.checked_sub(1)?;
            if depth == 0 && i + 1 != lines.len() {
                return None;
            }
        }
        // Le `>` de la chaine ramene a la piste.
        if place == 1 && closes(l) && depth == 1 {
            place = 2;
        }
        match place {
            0 => c.before.push(l),
            1 => {
                if depth == 2 && l.trim_start().starts_with("BYPASS") {
                    c.fx.push(Vec::new());
                }
                c.fx.last_mut().unwrap_or(&mut c.head).push(l);
            }
            _ => c.after.push(l),
        }
        if opens(l).is_some() {
            depth += 1;
        }
        if chain {
            place = 1;
        }
    }
    if depth != 0 || place == 1 {
        return None;
    }
    if place == 0 {
        // Aucun effet encore : la chaine vit avant les items.
        let end = c.before.len() - 1;
        let at = c.before.iter().position(|l| opens(l) == Some("ITEM"));
        c.after = c.before.split_off(at.unwrap_or(end));
        c.after.insert(0, ">");
        c.before.push("<FXCHAIN");
        c.head = vec!["SHOW 0", "LASTSEL 0", "DOCKED 0"];
    }
    Some(c)
}

fn is_tap(fx: &[&str]) -> bool {
    fx.iter()
        .any(|l| opens(l) == Some("JS") && l.replace('\\', "/").contains(FILE))
}

/// Un effet qui tourne, sans son contenu : sa place, son nom, ses pattes, ses
/// liens et ses enveloppes restent.
fn hollow<'a>(fx: &[&'a str], out: &mut Vec<&'a str>) {
    let (mut depth, mut skip) = (0usize, None);
    let mut clap = false;
    for &l in fx {
        if closes(l) {
            depth = depth.saturating_sub(1);
            if skip == Some(depth) {
                skip = None;
            }
            clap &= depth > 0;
        }
        if skip.is_none() {
            out.push(l);
        }
        if let Some(tag) = opens(l) {
            let data = match tag {
                "VST" | "JS" | "JS_SER" => depth == 0,
                "STATE" => clap && depth == 1,
                _ => false,
            };
            clap |= tag == "CLAP" && depth == 0;
            if data && skip.is_none() {
                skip = Some(depth);
            }
            depth += 1;
        }
    }
}

/// Le texte de la piste avec une prise, une seule, au bout (`guid` : son
/// identite si elle est neuve), ou sans aucune. `live` : pour chaque effet de
/// la chaine, prises comprises, vrai s'il tourne.
pub(crate) fn put(text: &str, live: &[bool], guid: Option<&str>) -> Option<String> {
    let c = cut(text)?;
    if c.fx.len() != live.len() {
        return None;
    }
    let mut out = c.before;
    out.extend(&c.head);
    let mut tap = None;
    for (fx, &live) in c.fx.iter().zip(live) {
        match (is_tap(fx), live) {
            (true, _) => tap = Some(fx),
            (false, true) => hollow(fx, &mut out),
            (false, false) => out.extend(fx),
        }
    }
    let id;
    let zeros = format!("0{}", " -".repeat(63));
    let file = format!("<JS {FILE} \"\"");
    match (guid, tap) {
        (Some(_), Some(fx)) => out.extend(fx),
        (Some(g), None) => {
            id = format!("FXID {g}");
            out.extend(["BYPASS 0 0 0", &file, &zeros, ">", "FLOATPOS 0 0 0 0"]);
            out.extend([id.as_str(), "WAK 0 0"]);
        }
        (None, _) => {}
    }
    out.extend(&c.after);
    let mut s = out.join("\n");
    s.push('\n');
    Some(s)
}

/// Ce qu'un effet a de contenu : tout, sauf sa premiere ligne.
fn weight(fx: &[&str]) -> usize {
    fx.iter().skip(1).map(|l| l.trim().len()).sum()
}

/// Tous les effets d'avant sont la, dans l'ordre, avec leur contenu (`live` :
/// celui d'avant ; les prises ne comptent pas).
pub(crate) fn kept(before: &str, after: &str, live: &[bool]) -> bool {
    let (Some(a), Some(b)) = (cut(before), cut(after)) else {
        return false;
    };
    let old = a.fx.iter().zip(live).filter(|(f, _)| !is_tap(f));
    let new: Vec<_> = b.fx.iter().filter(|f| !is_tap(f)).collect();
    let id = |fx: &[&str]| -> Option<String> {
        let l = fx.iter().find(|l| l.trim_start().starts_with("FXID"))?;
        Some(l.trim().to_string())
    };
    old.clone().count() == new.len()
        && old.zip(new).all(|((f, &live), g)| {
            // Le texte d'un effet qui tourne change un peu d'une lecture a
            // l'autre (une date) ; jamais de moitie.
            let same = if live {
                weight(g) * 2 >= weight(f)
            } else {
                f == g
            };
            id(f) == id(g) && same
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: &str = "{12345678-0000-0000-0000-000000000009}";

    fn fx(name: &str, id: u32, body: &str) -> String {
        format!(
            "BYPASS 0 0 0\n<{name}\n{body}>\nFLOATPOS 0 0 0 0\nFXID {{{id}}}\n<PARMENV 0 0 1 0.5\nACT 1 -1\nPT 0 0.5 0\n>\nWAK 0 0\n"
        )
    }

    fn track(chain: &str) -> String {
        format!(
            "<TRACK {{T}}\nNAME a\n<FXCHAIN_REC\nBYPASS 0 0 0\n>\n<FXCHAIN\nSHOW 0\nLASTSEL 0\nDOCKED 0\n{chain}>\n<ITEM\n<SOURCE WAVE\nFILE \"x.wav\"\n>\n<TAKEFX\nBYPASS 0 0 0\n>\n>\n>\n"
        )
    }

    fn all() -> String {
        fx(
            "VST \"VST3i: Gros\" gros.vst3 0 \"\" 1{2}",
            1,
            "AAAA\nBBBB\n",
        ) + &fx("JS CP_Studio/x.jsfx \"\"", 2, "0.5 0.25 -\n")
            + "<JS_SER\nCCCC\n>\n"
            + &fx(
                "CLAP \"CLAPi: S\" s.id \"\"",
                3,
                "CFG 4 760 335 \"\"\n<IN_PINS\n>\n<STATE\nDDDD\n>\n",
            )
            + &fx(
                "CONTAINER Container \"\"",
                4,
                "BYPASS 0 0 0\n<VST \"In\" i\nEEEE\n>\nFXID {5}\n",
            )
    }

    #[test]
    fn une_prise_au_bout_et_rien_ne_se_perd() {
        let t = track(&all());
        // Hors ligne ou manquants : le texte entier, tel quel.
        let s = put(&t, &[false; 4], Some(G)).unwrap();
        assert!(s.contains(FILE) && s.contains(G));
        assert_eq!(
            put(&s, &[false, false, false, false, true], None).unwrap(),
            t
        );
        assert!(kept(&t, &s, &[false; 4]));
        // La prise est dans la chaine de la piste, apres le conteneur, et
        // celle de l'entree ou d'un item n'est pas touchee.
        let (tap, after) = (s.find(FILE).unwrap(), s.find("<ITEM").unwrap());
        assert!(s.find("FXID {4}").unwrap() < tap && tap < after);
    }

    #[test]
    fn un_effet_qui_tourne_part_sans_son_contenu() {
        let t = track(&all());
        let s = put(&t, &[true, true, true, false], Some(G)).unwrap();
        for data in ["AAAA", "BBBB", "0.5 0.25", "CCCC", "DDDD"] {
            assert!(!s.contains(data), "{data}");
        }
        // Le conteneur (jamais vide) et tout le reste sont la.
        for keep in [
            "EEEE",
            "CFG 4",
            "<IN_PINS",
            "PT 0 0.5 0",
            "FXID {1}",
            "<JS_SER",
            "<STATE",
        ] {
            assert!(s.contains(keep), "{keep}");
        }
        assert_eq!(s.matches("<PARMENV").count(), 4);
        // Les blocs se ferment tous.
        assert!(cut(&s).is_some());
        // REAPER aurait perdu le contenu : on le voit.
        assert!(!kept(&t, &s, &[false; 4]));
    }

    #[test]
    fn le_filet_voit_un_contenu_parti() {
        let body = "A".repeat(400) + "\n";
        let a = fx("VST \"V\" v", 1, &body);
        let t = track(&a);
        assert!(kept(&t, &t, &[true]));
        assert!(!kept(&t, &track(&fx("VST \"V\" v", 1, "")), &[true]));
        assert!(!kept(&t, &track(""), &[true]));
        assert!(!kept(&t, &track(&fx("VST \"V\" v", 7, &body)), &[true]));
        // Une date dans l'etat d'un effet qui tourne : ce n'est pas une perte.
        let b = track(&fx("VST \"V\" v", 1, &body.replacen('A', "B", 1)));
        assert!(kept(&t, &b, &[true]) && !kept(&t, &b, &[false]));
    }

    #[test]
    fn deux_prises_ou_une_au_milieu_redeviennent_une_au_bout() {
        let one = put(&track(""), &[], Some(G)).unwrap();
        let c = cut(&one).unwrap();
        let tap = c.fx[0].join("\n") + "\n";
        let t = track(&(tap.clone() + &fx("VST \"V\" v", 1, "AAAA\n") + &tap));
        let s = put(&t, &[true, false, true], Some("{autre}")).unwrap();
        assert_eq!(s.matches(FILE).count(), 1);
        // Celle qui etait la reste, avec son identite.
        assert!(s.contains(G) && !s.contains("{autre}"));
        assert!(s.find("AAAA").unwrap() < s.find(FILE).unwrap());
        assert_eq!(
            put(&t, &[true, false, true], None)
                .unwrap()
                .matches(FILE)
                .count(),
            0
        );
    }

    #[test]
    fn une_piste_sans_effet_et_un_texte_abime() {
        let bare = "<TRACK {T}\nNAME a\n<ITEM\nPOSITION 0\n>\n>\n";
        let s = put(bare, &[], Some(G)).unwrap();
        assert!(s.find("<FXCHAIN").unwrap() < s.find("<ITEM").unwrap());
        assert_eq!(cut(&s).unwrap().fx.len(), 1);
        let s = put("<TRACK\n>\n", &[], Some(G)).unwrap();
        assert_eq!(cut(&s).unwrap().fx.len(), 1);
        // Un compte qui ne tombe pas juste, un texte coupe : on n'ecrit rien.
        assert_eq!(put(&track(&all()), &[true; 3], Some(G)), None);
        for bad in ["", "<ITEM\n>\n", "<TRACK\n<FXCHAIN\n>\n", "<TRACK\n>\n>\n"] {
            assert_eq!(put(bad, &[], Some(G)), None, "{bad:?}");
        }
    }
}
