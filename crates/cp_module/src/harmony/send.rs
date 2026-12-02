//! Ecrire une idee, ou le morceau, dans Guitar Tab, au curseur d'edition.
//!
//! Guitar Tab range une guitare en trois pistes ; chaque prise audio y a son
//! item MIDI sur la piste tab (une corde par canal, le canal 0 la corde de
//! Mi aigu), et une prise sans analyse mais avec son MIDI se lit DEPUIS LE
//! MIDI, sans transcription. Harmony ecrit donc exactement ce couple :
//! - sur la piste audio de la guitare, la suite jouee par les cordes de
//!   l'outil (un guide, que l'on remplace en s'enregistrant) ;
//! - sur sa piste tab, l'item MIDI lie : chaque accord au doigte choisi
//!   (chacun pres du precedent, comme a l'ecoute), case par case.
//!
//! Le morceau ecrit aussi ses sections en regions de REAPER (« A · Verse »).
//! La guitare : celle choisie dans REAPER, sinon la premiere, sinon une
//! neuve.

use std::collections::HashMap;
use std::path::PathBuf;

use cp_harmony::pluck::{self, RNote, Room, Voice};
use cp_harmony::theory::Chord;
use cp_harmony::voicing::{TUNING, chain};
use cp_sys::items::QnNote;

use crate::App;

/// Un accord a ecrire : l'accord, sa duree (noires), la section qu'il
/// ouvre (son nom).
type Part = (Chord, f64, Option<String>);

/// Ce qu'une ecriture a pose (pour l'auto-test, qui le retire).
#[derive(Clone, Debug, Default)]
pub(crate) struct Sent {
    pub item: String,
    pub midi: Option<String>,
    pub notes: usize,
    pub regions: Vec<i32>,
    pub path: PathBuf,
    /// Les pistes creees (une guitare neuve).
    pub tracks: Vec<String>,
}

/// Un nom de fichier sans caractere interdit.
fn clean(s: &str) -> String {
    s.chars()
        .map(|c| if "\\/:*?\"<>|".contains(c) { '-' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

impl App {
    /// Ce qu'il faut ecrire : une idee (`Some`), ou le morceau.
    fn hmy_send_parts(&self, idea: Option<u32>) -> (String, Vec<Part>) {
        let b = &self.hmy.st.board;
        let label = |id: u32| {
            b.idea(id)
                .map(|i| format!("{} \u{b7} {}", i.letter, i.name))
                .unwrap_or_default()
        };
        match idea {
            Some(id) => {
                let parts = b
                    .idea(id)
                    .map(|i| {
                        i.steps
                            .iter()
                            .map(|s| (s.chord, f64::from(s.beats), None))
                            .collect()
                    })
                    .unwrap_or_default();
                (label(id), parts)
            }
            None => {
                let mut parts = Vec::new();
                for sec in &b.song {
                    let Some(i) = b.idea(sec.idea) else { continue };
                    for (k, s) in i.steps.iter().enumerate() {
                        let open = (k == 0).then(|| label(sec.idea));
                        parts.push((s.chord, f64::from(s.beats), open));
                    }
                }
                ("Song".to_string(), parts)
            }
        }
    }

    /// La piste audio de la guitare ou ecrire (la choisie, la premiere, ou
    /// une neuve), et son nom.
    fn hmy_send_guitar(&mut self) -> Option<(String, String, bool)> {
        let snap = self
            .r
            .snapshot_tracks(&["CPGT_role", "CPGT_bus", "CPGT_tab"], &[], &|_| false);
        let role = |t: &cp_sys::tracks::TrackSnap| t.ext[0].clone().unwrap_or_default();
        let guitars: Vec<&cp_sys::tracks::TrackSnap> =
            snap.iter().filter(|t| role(t) == "guitar").collect();
        let chosen = snap.iter().filter(|t| t.selected).find_map(|t| {
            guitars.iter().find(|g| {
                g.guid == t.guid
                    || g.ext[1].as_deref() == Some(t.guid.as_str())
                    || g.ext[2].as_deref() == Some(t.guid.as_str())
            })
        });
        let name_of = |g: &cp_sys::tracks::TrackSnap| {
            g.ext[1]
                .as_deref()
                .and_then(|b| snap.iter().find(|t| t.guid == b))
                .map_or_else(|| g.name.clone(), |b| b.name.clone())
        };
        if let Some(g) = chosen.or(guitars.first()) {
            return Some((g.guid.clone(), name_of(g), false));
        }
        let a = self.gtab_new_guitar()?;
        Some((a, "a new guitar".into(), true))
    }

    /// Les sons des hauteurs voulues : les fichiers de l'outil s'ils sont
    /// la, sinon calcules.
    fn hmy_send_voices(&self, pitches: &[u8], sr: f64) -> HashMap<u8, Voice> {
        let mut out = HashMap::new();
        let mut room: Option<Room> = None;
        for &p in pitches {
            let m = p.clamp(pluck::LOW, pluck::HIGH);
            let from_files = self.hmy.snd.dir.as_ref().and_then(|dir| {
                let rd = |wet: bool| {
                    std::fs::read(super::snd_path(dir, sr, m, wet))
                        .ok()
                        .and_then(|b| pluck::read_wav16(&b))
                };
                let (dry, wet) = (rd(false)?, rd(true)?);
                (dry.1 == sr as u32 && wet.1 == sr as u32).then(|| Voice {
                    dry: dry.2.iter().map(|v| v / pluck::DRY_GAIN as f32).collect(),
                    wet: wet.2.iter().map(|v| v / pluck::WET_GAIN as f32).collect(),
                })
            });
            let v = match from_files {
                Some(v) => v,
                None => pluck::voice(m, room.get_or_insert_with(|| Room::new(sr))),
            };
            out.insert(p, v);
        }
        out
    }

    /// Ecrit une idee (`Some`) ou le morceau dans Guitar Tab, au curseur
    /// d'edition. Un seul pas d'annulation.
    pub(super) fn hmy_send(&mut self, idea: Option<u32>) -> Option<Sent> {
        let r = self.r;
        let (name, parts) = self.hmy_send_parts(idea);
        if parts.is_empty() {
            self.hmy_say("Nothing to write");
            return None;
        }
        let Some((audio, gname, fresh)) = self.hmy_send_guitar() else {
            self.hmy_say("No guitar to write to");
            return None;
        };
        let Some(tab) = self.gtab_tab_track(&audio) else {
            self.hmy_say("No tab track");
            return None;
        };
        let mut tracks = Vec::new();
        if fresh {
            tracks.push(audio.clone());
            tracks.push(tab.clone());
            if let Some(b) = r.track_ext(&audio, "CPGT_bus") {
                tracks.push(b);
            }
        }
        let sr = {
            let s = self.host.audio_srate();
            if s > 1000.0 { s } else { 48000.0 }
        };
        // Les accords, chacun pres du precedent (comme a l'ecoute).
        let chords: Vec<Chord> = parts.iter().map(|p| p.0).collect();
        let vs = chain(&chords, self.hmy.st.voicing());
        let q0 = r.time_to_qn(r.cursor_position());
        let t0 = r.qn_to_time(q0);
        let mut notes: Vec<QnNote> = Vec::new();
        let mut rn: Vec<RNote> = Vec::new();
        let mut sections: Vec<(f64, String)> = Vec::new();
        let mut q = q0;
        for (k, (_, beats, open)) in parts.iter().enumerate() {
            if let Some(s) = open {
                sections.push((q, s.clone()));
            }
            let (qa, qb) = (q, q + beats);
            if let Some(Some(v)) = vs.get(k) {
                let (ta, tb) = (r.qn_to_time(qa) - t0, r.qn_to_time(qb) - t0);
                let mut n = 0;
                for (i, &f) in v.frets.iter().enumerate() {
                    if f < 0 {
                        continue;
                    }
                    let p = TUNING[i] + f as u8;
                    notes.push(QnNote {
                        qn0: qa,
                        qn1: qb - 0.02,
                        pitch: i32::from(p),
                        chan: 5 - i as i32,
                        vel: 96,
                    });
                    // Gratte vers l'aigu, comme l'outil joue un accord.
                    rn.push(RNote {
                        p,
                        t0: ta + f64::from(n) * 0.022,
                        t1: (tb - 0.04).max(ta + 0.05),
                        gain: 0.5 * if n == 0 { 1.0 } else { 0.85 },
                    });
                    n += 1;
                }
            }
            q = qb;
        }
        let t1 = r.qn_to_time(q);
        // Le guide : la suite jouee par les cordes de l'outil.
        let mut ps: Vec<u8> = rn.iter().map(|n| n.p).collect();
        ps.sort_unstable();
        ps.dedup();
        let voices = self.hmy_send_voices(&ps, sr);
        let wav = pluck::render(&rn, t1 - t0, sr, &voices);
        let dir: PathBuf = r
            .record_path()
            .or_else(|| {
                r.resource_path()
                    .map(|p| p.join("Data").join("CP_Studio").join("harmony"))
            })
            .unwrap_or_else(std::env::temp_dir);
        let _ = std::fs::create_dir_all(&dir);
        let stem = clean(&format!("Harmony {name}"));
        let mut path = dir.join(format!("{stem}.wav"));
        let mut k = 2;
        while path.exists() {
            path = dir.join(format!("{stem} {k}.wav"));
            k += 1;
        }
        if let Err(e) = std::fs::write(&path, pluck::wav16(&wav, 2, sr as u32, 1.0)) {
            self.hmy_say(format!("Not written ({e})"));
            return None;
        }
        r.undo_begin();
        let Some(item) = r.insert_audio_item(&audio, &path.to_string_lossy(), t0) else {
            r.undo_end("CP Harmony: write to Guitar Tab", -1);
            self.hmy_say("The audio item could not be created");
            return None;
        };
        let take = r.active_take_guid(&item).unwrap_or_default();
        let midi = r.create_midi_item_on(&tab, &format!("Tab: {name}"), t0, t1);
        if let Some(m) = &midi {
            r.set_midi_notes(m, &notes, &[], cp_tab::doc::BEND_RANGE as i32, "");
            // Le couple de Guitar Tab : l'audio et son MIDI se connaissent ;
            // la prise sans analyse se lit depuis le MIDI.
            r.set_item_ext(&item, "CPGT_midi", m);
            r.set_item_ext(m, "CPGT_src", &item);
            r.set_item_ext(m, "CPGT_take", &take);
            r.set_item_ext(m, "CPGT_aoffs", "0.000000000");
        }
        let mut regions = Vec::new();
        for (k, (qa, label)) in sections.iter().enumerate() {
            let qb = sections.get(k + 1).map_or(q, |s| s.0);
            if let Some(i) = r.add_region(r.qn_to_time(*qa), r.qn_to_time(qb), label) {
                regions.push(i);
            }
        }
        r.undo_end("CP Harmony: write to Guitar Tab", -1);
        r.refresh_arrange();
        self.hmy_say(format!("Written to {gname}"));
        self.host.info(&format!(
            "Harmony : {name} ecrit dans Guitar Tab ({gname}) : {} accords, {} notes, {} sections, {:.1} s",
            parts.len(),
            notes.len(),
            sections.len(),
            t1 - t0
        ));
        Some(Sent {
            item,
            midi,
            notes: notes.len(),
            regions,
            path,
            tracks,
        })
    }
}
