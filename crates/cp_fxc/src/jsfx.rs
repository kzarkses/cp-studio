//! Les curseurs d'un JSFX lus dans son texte : leur defaut, leur course,
//! leur forme.
//!
//! REAPER ne donne le defaut d'un parametre par aucune fonction ; celui d'un
//! curseur de JSFX est ecrit dans le fichier (`sliderN:nom=defaut<min,max,
//! pas>libelle`), et c'est lui que l'interface de REAPER remet. Le double-clic
//! d'un bouton de la WorkStation le prend la (les JSFX du systeme, les effets
//! maison, tout autre JSFX), et la loi de sa forme donne la valeur normalisee
//! que REAPER parle.

use crate::links::Unit;

/// LA COURSE D'UN CURSEUR dans REAPER, de `lo` a `hi` (deja courbes par sa
/// forme : ln pour `:log`).
///
/// ⚠ UNE COURSE A CHEVAL SUR ZERO A ZERO AU MILIEU, meme de travers : un gain
/// de -24 a 12 dB rend 0,5 a 0 dB ; un `:log` de 0,05 a 5 rend 0,5 a 1
/// (mesure le 2026-12-24 sur les 565 curseurs des effets maison et du
/// sequenceur, `laws` de l'essai REAPER). La lire toute droite montrait un EQ
/// a plat a -6 dB, et rendait un HI de 9 pour 7.
pub fn course(lo: f64, hi: f64) -> Unit {
    let mid = if lo.min(hi) < 0.0 && lo.max(hi) > 0.0 {
        0.0
    } else {
        (lo + hi) / 2.0
    };
    Unit::new(lo, hi, mid)
}

/// La forme d'un curseur : elle courbe la valeur normalisee de REAPER.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Lin,
    /// `:log` : le normalise est lineaire sur ln(v).
    Log,
    /// `:sqr` : le normalise est lineaire sur la racine (signee) de v.
    Sqr,
    /// Une autre forme (`:log=centre`, `:pow=x`...) : sa loi n'est pas
    /// connue ici.
    Other,
}

/// Un curseur d'un JSFX.
#[derive(Clone, Debug, PartialEq)]
pub struct Slider {
    /// Son numero (`sliderN`).
    pub n: usize,
    /// Son defaut, sa course (unites du JSFX).
    pub def: f64,
    pub lo: f64,
    pub hi: f64,
    pub shape: Shape,
    /// Son libelle, sans le « - » d'un curseur cache.
    pub label: String,
}

impl Slider {
    /// La valeur dans l'espace ou le normalise est lineaire.
    fn warp(&self, v: f64) -> Option<f64> {
        match self.shape {
            Shape::Lin => Some(v),
            Shape::Log => (v > 0.0).then(|| v.ln()),
            Shape::Sqr => Some(v.signum() * v.abs().sqrt()),
            Shape::Other => None,
        }
    }

    fn unwarp(&self, x: f64) -> Option<f64> {
        match self.shape {
            Shape::Lin => Some(x),
            Shape::Log => Some(x.exp()),
            Shape::Sqr => Some(x * x.abs()),
            Shape::Other => None,
        }
    }

    /// La valeur normalisee de REAPER (0..1) de `v` (unites du JSFX) ;
    /// aucune : une forme dont la loi n'est pas connue.
    pub fn norm(&self, v: f64) -> Option<f64> {
        let (a, b) = (self.warp(self.lo)?, self.warp(self.hi)?);
        let x = self.warp(v.clamp(self.lo.min(self.hi), self.lo.max(self.hi)))?;
        if (b - a).abs() < 1e-12 {
            return Some(0.0);
        }
        Some(course(a, b).norm(x))
    }

    /// La valeur (unites du JSFX) d'une valeur normalisee de REAPER.
    pub fn value(&self, n: f64) -> Option<f64> {
        let (a, b) = (self.warp(self.lo)?, self.warp(self.hi)?);
        if (b - a).abs() < 1e-12 {
            return Some(self.lo);
        }
        self.unwarp(course(a, b).raw(n))
    }

    /// Le defaut, normalise.
    pub fn norm_default(&self) -> Option<f64> {
        self.norm(self.def)
    }
}

/// Les curseurs d'un JSFX, dans l'ordre de leurs numeros (les curseurs de
/// fichier, `sliderN:/dossier:...`, n'en sont pas : ils n'ont ni course ni
/// defaut numerique).
pub fn sliders(src: &str) -> Vec<Slider> {
    let mut out: Vec<Slider> = src.lines().filter_map(slider_line).collect();
    out.sort_by_key(|s| s.n);
    out.dedup_by_key(|s| s.n);
    out
}

fn slider_line(line: &str) -> Option<Slider> {
    let rest = line.trim_start().strip_prefix("slider")?;
    let (num, body) = rest.split_once(':')?;
    let n: usize = num.trim().parse().ok()?;
    if n == 0 {
        return None;
    }
    // Le defaut : apres « nom= » (ou seul, a l'ancienne), avant « < ».
    let (head, tail) = body.split_once('<')?;
    let def_txt = head.rsplit_once('=').map_or(head, |(_, d)| d);
    let def: f64 = def_txt.trim().parse().ok()?;
    // La course s'arrete au « > » qui suit les noms entre accolades.
    let from = match tail.find('{') {
        Some(b) => b + tail[b..].find('}')?,
        None => 0,
    };
    let close = from + tail[from..].find('>')?;
    let range = &tail[..close];
    let label = tail[close + 1..].trim();
    let label = label.strip_prefix('-').unwrap_or(label).trim().to_string();
    let main = range.split('{').next().unwrap_or("");
    let (nums, shape) = match main.split_once(':') {
        Some((a, s)) => (
            a,
            match s.trim() {
                "log" => Shape::Log,
                "sqr" => Shape::Sqr,
                _ => Shape::Other,
            },
        ),
        None => (main, Shape::Lin),
    };
    let mut it = nums.split(',');
    let lo: f64 = it.next()?.trim().parse().ok()?;
    let hi: f64 = it.next()?.trim().parse().ok()?;
    Some(Slider {
        n,
        def,
        lo,
        hi,
        shape,
        label,
    })
}

/// Le curseur du parametre `p` d'un JSFX, `name` son nom tel que REAPER le
/// donne (vide : inconnu). REAPER numerote les curseurs presents dans
/// l'ordre de leurs numeros ; le nom le confirme, ou le retrouve quand un
/// trou dans les numeros decale le compte. Un nom que deux curseurs portent
/// (et que la place ne confirme pas) ne designe rien.
pub fn param<'a>(sl: &'a [Slider], p: usize, name: &str) -> Option<&'a Slider> {
    let name = name.trim();
    let name = name.strip_prefix('-').unwrap_or(name).trim();
    if let Some(s) = sl.get(p).filter(|s| name.is_empty() || s.label == name) {
        return Some(s);
    }
    let mut same = sl.iter().filter(|s| s.label == name);
    match (same.next(), same.next()) {
        (Some(s), None) => Some(s),
        (Some(_), Some(_)) => None,
        // Aucun curseur de ce nom (REAPER l'a decore) : la place.
        (None, _) => sl.get(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slots::{bank, bridge, notes};

    fn file(name: &str) -> Vec<Slider> {
        let path = format!(
            "{}/../cp_module/src/fxc_jsfx/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        sliders(&src)
    }

    #[test]
    fn every_way_of_writing_a_slider_reads() {
        let src = "desc:Essai\n\
                   slider1:gain=-6<-60,12,0.1>Gain (dB)\n\
                   slider3:0.25<0,1>-Cache\n\
                   slider2:mode=1<0,2,1{Un,Deux > trois,Quatre}>Mode\n\
                   slider4:/samples:none.wav:Son\n\
                   slider5:rate=1<0.01,20,0.01:log>Rate (Hz)\n\
                   slider6:slew=0.5<0,2,0.001:sqr>Slew\n\
                   slider7:f=440<20,20000,1:log=1000>Freq\n\
                   sliderchange=1;\n";
        let sl = sliders(src);
        let ns: Vec<usize> = sl.iter().map(|s| s.n).collect();
        assert_eq!(
            ns,
            vec![1, 2, 3, 5, 6, 7],
            "rangees, le curseur de fichier ecarte"
        );
        assert_eq!((sl[0].def, sl[0].lo, sl[0].hi), (-6.0, -60.0, 12.0));
        assert_eq!(sl[0].label, "Gain (dB)");
        // Un nom entre accolades peut porter un « > ».
        assert_eq!(
            (sl[1].def, sl[1].hi, sl[1].label.as_str()),
            (1.0, 2.0, "Mode")
        );
        // A l'ancienne, sans pas, cache.
        assert_eq!((sl[2].def, sl[2].label.as_str()), (0.25, "Cache"));
        assert_eq!(sl[3].shape, Shape::Log);
        assert_eq!(sl[4].shape, Shape::Sqr);
        assert_eq!(sl[5].shape, Shape::Other);
        assert_eq!(
            sl[5].norm_default(),
            None,
            "une loi inconnue ne devine rien"
        );
        // Zero au milieu : -6 dB sur -60..12.
        assert!((sl[0].norm_default().unwrap() - 0.45).abs() < 1e-12);
        assert!((sl[0].norm(0.0).unwrap() - 0.5).abs() < 1e-12);
        assert!((sl[0].value(0.75).unwrap() - 6.0).abs() < 1e-12);
        // Une vitesse en log : 1 Hz au milieu, meme de 0,01 a 20.
        assert!((sl[3].norm_default().unwrap() - 0.5).abs() < 1e-12);
        for s in &sl[..5] {
            for k in 0..=20 {
                let n = f64::from(k) / 20.0;
                let back = s.norm(s.value(n).unwrap()).unwrap();
                assert!((back - n).abs() < 1e-9, "{} {n} {back}", s.label);
            }
        }
    }

    #[test]
    fn the_shapes_follow_the_laws_the_module_reads_with() {
        // Le module lit un LFO : sa vitesse par `migrate::lfo_hz`, slew = 2 n^2.
        let lfo = file("CP_Mod LFO.jsfx");
        let rate = param(&lfo, bank::rate(3), "").unwrap();
        assert_eq!(rate.shape, Shape::Log);
        let n = rate.norm_default().unwrap();
        assert!((crate::migrate::lfo_hz(n) - rate.def).abs() < 1e-9, "{n}");
        assert!((rate.value(n).unwrap() - rate.def).abs() < 1e-9);
        let slew = param(&lfo, bank::slew(3), "").unwrap();
        assert_eq!(slew.shape, Shape::Sqr);
        let n = slew.norm(0.5).unwrap();
        assert!((2.0 * n * n - 0.5).abs() < 1e-12);
        assert!((slew.value(n).unwrap() - 0.5).abs() < 1e-12);
        // La phase (0..1) et la courbe (-1..1) : lineaires, au repos.
        let ph = param(&lfo, bank::phase(3), "").unwrap();
        assert_eq!((ph.norm_default(), ph.lo, ph.hi), (Some(0.0), 0.0, 1.0));
        let cu = param(&lfo, bank::curve(3), "").unwrap();
        assert_eq!(cu.norm_default(), Some(0.5));
    }

    #[test]
    fn the_system_jsfx_give_the_defaults_of_their_knobs() {
        // Le sequenceur : numerote sans trou, le swing et la transposition
        // au repos.
        let s = file("FX Constellation - Sequencer.jsfx");
        assert!(s.iter().enumerate().all(|(i, x)| x.n == i + 1));
        assert_eq!(param(&s, 4, "Swing (%)").unwrap().def, 0.0);
        assert_eq!(param(&s, 9, "").unwrap().norm_default(), Some(0.5));
        // Les macros : 0, de 0 a 1.
        let b = file("FX Constellation Bridge.jsfx");
        for m in 0..8 {
            let x = param(&b, bridge::MACRO_IN + m, "").unwrap();
            assert_eq!((x.def, x.lo, x.hi), (0.0, 0.0, 1.0), "macro {m}");
        }
        // Les enveloppes : leurs bornes sont celles que le modele connait.
        let nt = file("FX Constellation - Notes.jsfx");
        for e in 0..4 {
            for k in 0..notes::E_OUT {
                let x = param(&nt, notes::env_p(e, k), "").unwrap();
                assert_eq!((x.lo, x.hi), notes::ENV_RANGE[k], "ENV {} champ {k}", e + 1);
            }
        }
    }

    #[test]
    fn a_gap_in_the_numbers_is_found_by_name() {
        let src = "slider1:a=1<0,10,1>Alpha\nslider4:b=2<0,10,1>Beta\nslider5:c=3<0,10,1>Gamma\n";
        let sl = sliders(src);
        // REAPER compte les curseurs presents : Beta est le parametre 1.
        assert_eq!(param(&sl, 1, "Beta").unwrap().def, 2.0);
        // Un compte decale : le nom retrouve le bon.
        assert_eq!(param(&sl, 3, "Gamma").unwrap().def, 3.0);
        // Un nom inconnu : la place.
        assert_eq!(param(&sl, 2, "Gamma (x)").unwrap().def, 3.0);
        assert!(param(&sl, 7, "Delta").is_none());
    }
}
