//! Le son d'une source, et ce qu'on en mesure au fil de l'eau.

/// Ou en est la musique au DERNIER echantillon pousse.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beat {
    pub playing: bool,
    /// Le numero de la mesure, et la place dedans (noires).
    pub bar: i64,
    pub in_bar: f64,
    /// La longueur de la mesure (noires) ; 0 : inconnue.
    pub bar_len: f64,
    pub bpm: f64,
}

/// Une source : ses derniers echantillons (stereo), sa sonie, son onde.
#[derive(Clone, Debug, Default)]
pub struct Source {
    srate: f64,
    at: Beat,
}

impl Source {
    pub fn new() -> Source {
        Source::default()
    }

    /// Une autre piste : rien de l'ancienne ne reste.
    pub fn reset(&mut self) {
        *self = Source::new();
    }

    /// La suite du son (`l` et `r` de meme longueur, de 0 a plusieurs
    /// milliers d'echantillons), dans l'ordre et sans trou. Une autre
    /// frequence d'echantillonnage repart de zero. N'alloue rien en regime.
    pub fn push(&mut self, srate: f64, l: &[f32], r: &[f32], at: Beat) {
        let _ = (l, r);
        self.srate = srate;
        self.at = at;
    }

    /// Du son a manque (l'anneau a deborde) : les fenetres glissantes
    /// repartent, les mesures totales restent.
    pub fn gap(&mut self) {}

    /// Plus rien ne bouge : silence, et toutes les queues sont retombees.
    /// Les images peuvent s'arreter.
    pub fn at_rest(&self) -> bool {
        true
    }

    /// Remet a zero la sonie totale et la crete.
    pub fn reset_loudness(&mut self) {}

    /// La sonie courte (3 s), en LUFS ; `None` : rien d'audible.
    pub fn short_lufs(&self) -> Option<f32> {
        None
    }
}
