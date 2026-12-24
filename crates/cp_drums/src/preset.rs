//! Le preset de kit d'un kit d'usine : ses chemins, ses reglages de pad.

use cp_sampler::{P, preset::KitPreset};

use crate::{Kit, Role, files};

/// Les charlestons se coupent entre elles.
const HATS: f64 = 1.0;
/// Une grosse caisse longue se coupe elle-meme : deux graves qui se
/// recouvrent s'annulent.
const SUB: f64 = 2.0;

/// La place dans l'image, vue du batteur : legere, un casque ne penche pas.
fn pan(role: Role) -> f64 {
    match role {
        Role::Kick | Role::Snare | Role::Clap => 0.0,
        Role::Rim => -0.05,
        Role::Backbeat => 0.05,
        Role::ClosedHat | Role::PedalHat | Role::OpenHat => 0.12,
        Role::LowTom => 0.18,
        Role::MidTom => 0.0,
        Role::HighTom => -0.18,
        Role::Low => -0.15,
        Role::Bell => 0.15,
        Role::Shake => -0.20,
        Role::Crash => -0.15,
        Role::Ride => 0.20,
    }
}

/// Le preset d'un kit d'usine. La balance est dans les sons : tous les
/// volumes a 0 dB, toutes les sorties sur la premiere paire.
pub fn preset(kit: &Kit) -> KitPreset {
    let mut pr = KitPreset::default();
    for role in Role::ALL {
        let i = role.pad();
        let pad = &mut pr.pads[i];
        pad.path = Some(files::path(kit, i));
        let mut set = |p: P, v: f64| pad.v[p.k()] = p.clamp(v);
        // Le micro de la batterie enregistree a deja place ses futs.
        set(P::Pan, if kit.make.is_some() { pan(role) } else { 0.0 });
        // Les fichiers finissent deja a zero : une chute plus longue
        // rognerait les coups les plus brefs.
        set(P::Release, 5.0);
        match role {
            Role::ClosedHat | Role::PedalHat | Role::OpenHat => set(P::Choke, HATS),
            Role::Kick if matches!(kit.name, "Eight" | "Trap") => set(P::Choke, SUB),
            _ => {}
        }
    }
    pr
}
