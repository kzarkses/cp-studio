//! LA CARTE SON ET SES INTERRUPTIONS, pour Audio Check.
//!
//! Une carte son USB n'a pas d'interruption a elle : c'est celle du controleur
//! USB ou elle est branchee. [`cards`] remonte donc de chaque sortie audio a
//! son appareil, puis au premier peripherique PCI : c'est lui qu'on deplace.
//!
//! Le reglage est celui que Microsoft documente (« Interrupt Affinity ») :
//! `DevicePolicy = 4` et `AssignmentSetOverride`, un masque de processeurs. Il
//! prend effet quand Windows redemarre, et s'annule en l'effacant.

use std::ffi::c_void;
use std::ptr::null_mut;

use crate::win::{wide, wide_os};

type Raw = *mut c_void;

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_ID_List_SizeW(n: *mut u32, filter: *const u16, flags: u32) -> u32;
    fn CM_Get_Device_ID_ListW(filter: *const u16, b: *mut u16, n: u32, flags: u32) -> u32;
    fn CM_Locate_DevNodeW(out: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_Parent(out: *mut u32, dev: u32, flags: u32) -> u32;
    fn CM_Get_Device_IDW(dev: u32, b: *mut u16, n: u32, flags: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(
        dev: u32,
        prop: u32,
        ty: *mut u32,
        b: *mut u8,
        n: *mut u32,
        flags: u32,
    ) -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(root: Raw, sub: *const u16, opt: u32, access: u32, out: *mut Raw) -> i32;
    fn RegCreateKeyExW(
        root: Raw,
        sub: *const u16,
        r: u32,
        class: *const u16,
        opt: u32,
        access: u32,
        sec: Raw,
        out: *mut Raw,
        disp: *mut u32,
    ) -> i32;
    fn RegSetValueExW(k: Raw, name: *const u16, r: u32, ty: u32, data: *const u8, n: u32) -> i32;
    fn RegDeleteValueW(k: Raw, name: *const u16) -> i32;
    fn RegQueryValueExW(
        k: Raw,
        name: *const u16,
        r: Raw,
        ty: *mut u32,
        data: *mut u8,
        n: *mut u32,
    ) -> i32;
    fn RegQueryInfoKeyW(
        k: Raw,
        class: *mut u16,
        class_n: *mut u32,
        r: Raw,
        subs: *mut u32,
        max_sub: *mut u32,
        max_class: *mut u32,
        values: *mut u32,
        max_name: *mut u32,
        max_data: *mut u32,
        sec: *mut u32,
        written: *mut u64,
    ) -> i32;
    fn RegCloseKey(k: Raw) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
    fn GetSystemTimeAsFileTime(t: *mut u64);
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn IsUserAnAdmin() -> i32;
    fn ShellExecuteW(
        h: Raw,
        op: *const u16,
        file: *const u16,
        args: *const u16,
        dir: *const u16,
        show: i32,
    ) -> Raw;
}

/// Une carte son et le peripherique PCI qui porte ses interruptions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// Branchee en USB.
    pub usb: bool,
    /// Le son d'une carte graphique (HDMI) : la derniere proposee.
    pub display: bool,
    /// Le nom Windows du controleur (`PCI\...`).
    pub controller: String,
}

fn text(b: &[u16]) -> String {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf16_lossy(&b[..n])
}

fn locate(id: &str) -> Option<u32> {
    let (w, mut d) = (wide(id), 0);
    // SAFETY: chaine terminee par zero, sortie a nous.
    (unsafe { CM_Locate_DevNodeW(&mut d, w.as_ptr(), 0) } == 0).then_some(d)
}

fn parent(dev: u32) -> Option<u32> {
    let mut d = 0;
    // SAFETY: un appareil qui n'existe plus est refuse, pas lu.
    (unsafe { CM_Get_Parent(&mut d, dev, 0) } == 0).then_some(d)
}

fn id_of(dev: u32) -> String {
    let mut b = [0u16; 400];
    // SAFETY: la taille donnee est celle du tampon.
    let r = unsafe { CM_Get_Device_IDW(dev, b.as_mut_ptr(), b.len() as u32, 0) };
    if r == 0 { text(&b) } else { String::new() }
}

/// Le nom que Windows montre : le nom choisi par le pilote, sinon sa
/// description.
fn name_of(dev: u32) -> String {
    const FRIENDLY: u32 = 0x0D;
    const DESC: u32 = 0x01;
    for prop in [FRIENDLY, DESC] {
        let mut b = [0u16; 256];
        let mut n = (b.len() * 2) as u32;
        // SAFETY: `n` est la taille du tampon en octets.
        let r = unsafe {
            CM_Get_DevNode_Registry_PropertyW(
                dev,
                prop,
                null_mut(),
                b.as_mut_ptr().cast(),
                &mut n,
                0,
            )
        };
        let s = text(&b);
        if r == 0 && !s.trim().is_empty() {
            return s.trim().to_string();
        }
    }
    String::new()
}

/// Le nom montre d'une sortie audio (son nom technique : `{0.0.0...}.{...}`).
pub fn endpoint_name(id: &str) -> String {
    locate(&format!(r"SWD\MMDEVAPI\{id}")).map_or_else(String::new, name_of)
}

/// Les sorties et entrees audio presentes, telles que Windows les nomme.
fn endpoints() -> Vec<String> {
    const ENUMERATOR_PRESENT: u32 = 0x1 | 0x100;
    let filter = wide(r"SWD\MMDEVAPI");
    let mut n = 0;
    // SAFETY: chaine terminee par zero ; la liste est lue dans un tampon de la
    // taille demandee.
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut n, filter.as_ptr(), ENUMERATOR_PRESENT) != 0 {
            return Vec::new();
        }
        let mut b = vec![0u16; n as usize + 1];
        if CM_Get_Device_ID_ListW(filter.as_ptr(), b.as_mut_ptr(), n, ENUMERATOR_PRESENT) != 0 {
            return Vec::new();
        }
        b.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .filter(|s| is_audio(s))
            .collect()
    }
}

/// Une sortie ou une entree AUDIO. Windows range les ports MIDI au meme
/// endroit (`MIDII_...`) : un clavier USB n'est pas une carte son.
fn is_audio(endpoint: &str) -> bool {
    starts(endpoint, r"SWD\MMDEVAPI\{0.0.")
}

/// De l'appareil au premier peripherique PCI : (son nom, passe par l'USB).
fn controller(chain: &[String]) -> Option<(String, bool)> {
    let i = chain.iter().position(|s| starts(s, r"PCI\"))?;
    let usb = chain[..i].iter().any(|s| starts(s, r"USB\"));
    Some((chain[i].clone(), usb))
}

fn starts(s: &str, p: &str) -> bool {
    s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p))
}

fn is_display(chain: &[String]) -> bool {
    let up = chain.join(" ").to_uppercase();
    !up.contains(r"USB\") && (up.contains("VEN_10DE") || up.contains("VEN_1002&DEV_AA"))
}

/// Les cartes son de ce PC, l'USB d'abord. Une carte virtuelle n'a pas
/// d'interruption : elle n'y est pas.
pub fn cards() -> Vec<Card> {
    let mut out: Vec<Card> = Vec::new();
    for e in endpoints() {
        let Some(dev) = locate(&e).and_then(parent) else {
            continue;
        };
        let mut chain = vec![id_of(dev)];
        let mut d = dev;
        while let Some(p) = parent(d) {
            if chain.len() > 24 {
                break;
            }
            chain.push(id_of(p));
            d = p;
        }
        let Some((controller, usb)) = controller(&chain) else {
            continue;
        };
        let c = Card {
            name: name_of(dev),
            usb,
            display: is_display(&chain),
            controller,
        };
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out.sort_by_key(|c| (!c.usb, c.display));
    out
}

// ---------------------------------------------------------------------------
// Le reglage
// ---------------------------------------------------------------------------

const HKLM: Raw = 0x8000_0002_u32 as i32 as isize as Raw;
const READ: u32 = 0x2_0019;
const WRITE: u32 = 0x2_0006;
const POLICY: &str = "DevicePolicy";
const MASK: &str = "AssignmentSetOverride";
const SPECIFIED: u32 = 4;

/// Une cle ouverte, refermee toute seule.
struct Key(Raw);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: ouverte par nous, fermee une fois.
        unsafe { RegCloseKey(self.0) };
    }
}

fn path(controller: &str) -> String {
    format!(
        r"SYSTEM\CurrentControlSet\Enum\{controller}\Device Parameters\Interrupt Management\Affinity Policy"
    )
}

fn open(controller: &str) -> Option<Key> {
    let (p, mut k) = (wide(&path(controller)), null_mut());
    // SAFETY: chaine terminee par zero, sortie a nous.
    (unsafe { RegOpenKeyExW(HKLM, p.as_ptr(), 0, READ, &mut k) } == 0).then(|| Key(k))
}

fn create(controller: &str) -> Result<Key, u32> {
    let (p, mut k) = (wide(&path(controller)), null_mut());
    // SAFETY: chaine terminee par zero, sorties a nous.
    let r = unsafe {
        RegCreateKeyExW(
            HKLM,
            p.as_ptr(),
            0,
            std::ptr::null(),
            0,
            WRITE,
            null_mut(),
            &mut k,
            null_mut(),
        )
    };
    if r == 0 { Ok(Key(k)) } else { Err(r as u32) }
}

/// Au plus huit octets d'une valeur, petit-boutiste.
fn value(k: &Key, name: &str) -> Option<u64> {
    let w = wide(name);
    let (mut b, mut n) = ([0u8; 8], 8u32);
    // SAFETY: `n` est la taille du tampon ; une valeur plus longue est refusee.
    let r = unsafe {
        RegQueryValueExW(
            k.0,
            w.as_ptr(),
            null_mut(),
            null_mut(),
            b.as_mut_ptr(),
            &mut n,
        )
    };
    (r == 0).then(|| u64::from_le_bytes(b))
}

fn set(k: &Key, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
    let w = wide(name);
    // SAFETY: nom termine par zero, `data` de la taille donnee.
    let r = unsafe { RegSetValueExW(k.0, w.as_ptr(), 0, ty, data.as_ptr(), data.len() as u32) };
    if r == 0 { Ok(()) } else { Err(r as u32) }
}

fn unset(k: &Key, name: &str) -> Result<(), u32> {
    const NOT_FOUND: i32 = 2;
    let w = wide(name);
    // SAFETY: nom termine par zero.
    match unsafe { RegDeleteValueW(k.0, w.as_ptr()) } {
        0 | NOT_FOUND => Ok(()),
        r => Err(r as u32),
    }
}

/// Ou Windows doit poser les interruptions d'un peripherique.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub policy: Option<u32>,
    pub mask: Option<u64>,
}

impl Policy {
    /// Un seul processeur, et le bon mode.
    pub fn on(cpu: u8) -> Policy {
        Policy {
            policy: Some(SPECIFIED),
            mask: Some(1u64 << (cpu & 63)),
        }
    }

    /// Le processeur impose, s'il n'y en a qu'un.
    pub fn cpu(&self) -> Option<u8> {
        match (self.policy, self.mask) {
            (Some(SPECIFIED), Some(m)) if m.is_power_of_two() => Some(m.trailing_zeros() as u8),
            _ => None,
        }
    }
}

pub fn policy(controller: &str) -> Policy {
    let Some(k) = open(controller) else {
        return Policy::default();
    };
    Policy {
        policy: value(&k, POLICY).map(|v| v as u32),
        mask: value(&k, MASK),
    }
}

/// Un masque, sans ses zeros de tete (Windows l'accepte de toute longueur).
fn mask_bytes(m: u64) -> Vec<u8> {
    let b = m.to_le_bytes();
    let n = b.iter().rposition(|&v| v != 0).map_or(1, |i| i + 1);
    b[..n].to_vec()
}

/// Ecrit le reglage (une valeur absente est effacee). Droits
/// d'administrateur ; effet au redemarrage de Windows.
pub fn set_policy(controller: &str, p: Policy) -> Result<(), u32> {
    const REG_BINARY: u32 = 3;
    const REG_DWORD: u32 = 4;
    if !starts(controller, r"PCI\") || locate(controller).is_none() {
        return Err(2);
    }
    let k = create(controller)?;
    match p.mask {
        Some(m) => set(&k, MASK, REG_BINARY, &mask_bytes(m))?,
        None => unset(&k, MASK)?,
    }
    match p.policy {
        Some(v) => set(&k, POLICY, REG_DWORD, &v.to_le_bytes()),
        None => unset(&k, POLICY),
    }
}

/// Le reglage a-t-il change depuis que Windows tourne ? (Il attend alors un
/// redemarrage.)
pub fn pending(controller: &str) -> bool {
    let Some(k) = open(controller) else {
        return false;
    };
    let (mut at, mut now) = (0u64, 0u64);
    // SAFETY: seules sorties demandees : la date de la cle, l'heure.
    let up = unsafe {
        let n = null_mut();
        let r = RegQueryInfoKeyW(k.0, null_mut(), n, null_mut(), n, n, n, n, n, n, n, &mut at);
        if r != 0 {
            return false;
        }
        GetSystemTimeAsFileTime(&mut now);
        GetTickCount64()
    };
    at > now.saturating_sub(up * 10_000)
}

// ---------------------------------------------------------------------------
// Les droits
// ---------------------------------------------------------------------------

/// Ce programme a-t-il les droits d'administrateur ?
pub fn elevated() -> bool {
    // SAFETY: aucune precondition.
    unsafe { IsUserAnAdmin() != 0 }
}

/// Relance ce programme avec ces droits (Windows demande). Faux si refuse.
pub fn elevate(args: &str) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let (op, exe, args) = (wide("runas"), wide_os(exe.as_os_str()), wide(args));
    // SAFETY: chaines terminees par zero, vivantes pendant l'appel.
    let r = unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            exe.as_ptr(),
            args.as_ptr(),
            std::ptr::null(),
            1,
        )
    };
    r as isize > 32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(s: &[&str]) -> Vec<String> {
        s.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_card_is_carried_by_its_first_pci_device() {
        let usb = chain(&[
            r"USB\VID_2A39&PID_3F82\2A",
            r"USB\ROOT_HUB30\5",
            r"PCI\VEN_1022&DEV_149C\4",
            r"PCI\VEN_1022&DEV_1484\3",
        ]);
        assert_eq!(
            controller(&usb),
            Some((r"PCI\VEN_1022&DEV_149C\4".into(), true))
        );
        let onboard = chain(&[r"HDAUDIO\FUNC_01&VEN_10EC", r"PCI\VEN_1022&DEV_1487\4"]);
        assert_eq!(
            controller(&onboard),
            Some((r"PCI\VEN_1022&DEV_1487\4".into(), false))
        );
        assert_eq!(controller(&chain(&[r"ROOT\MEDIA\0003"])), None);
        assert!(is_display(&chain(&[
            r"HDAUDIO\FUNC_01&VEN_10DE",
            r"PCI\VEN_10DE&DEV_10F9"
        ])));
        assert!(!is_display(&usb));
    }

    #[test]
    fn a_midi_keyboard_is_not_a_sound_card() {
        assert!(is_audio(r"SWD\MMDEVAPI\{0.0.0.00000000}.{C5351B80}"));
        assert!(is_audio(r"SWD\MMDEVAPI\{0.0.1.00000000}.{99263BB3}"));
        assert!(!is_audio(r"SWD\MMDEVAPI\MIDII_60F39FD6.P_0000"));
    }

    #[test]
    fn a_policy_names_one_processor() {
        assert_eq!(Policy::on(2).mask, Some(4));
        assert_eq!(Policy::on(2).cpu(), Some(2));
        assert_eq!(Policy::default().cpu(), None);
        let two = Policy {
            policy: Some(4),
            mask: Some(6),
        };
        assert_eq!(two.cpu(), None);
        assert_eq!(mask_bytes(4), [4]);
        assert_eq!(mask_bytes(1 << 17), [0, 0, 2]);
        assert_eq!(mask_bytes(0), [0]);
    }

    #[test]
    fn only_a_present_pci_device_is_ever_written() {
        assert!(set_policy(r"USB\VID_0000\1", Policy::on(1)).is_err());
        assert!(set_policy(r"PCI\VEN_0000&DEV_0000\nope", Policy::on(1)).is_err());
    }

    /// Ecrit pour de vrai, relit, rend. Droits d'administrateur, et le
    /// controleur a essayer dans `CP_IRQ_TEST` :
    /// `cargo test -p cp_sys -- --ignored a_real_policy`.
    #[test]
    #[ignore = "ecrit dans le registre de ce PC (administrateur)"]
    fn a_real_policy_is_written_and_given_back() {
        let id = std::env::var("CP_IRQ_TEST").expect("CP_IRQ_TEST");
        let was = policy(&id);
        let wrote = set_policy(&id, Policy::on(3));
        let seen = (policy(&id), pending(&id));
        let back = set_policy(&id, was);
        assert_eq!((wrote, back), (Ok(()), Ok(())));
        assert_eq!(seen, (Policy::on(3), true));
        assert_eq!(policy(&id), was);
    }

    /// Le vrai PC : tout ce qui est propose est porte par un vrai PCI.
    #[test]
    fn every_card_of_this_pc_has_a_controller() {
        for c in cards() {
            assert!(starts(&c.controller, r"PCI\"), "{c:?}");
            assert!(!c.name.is_empty(), "{c:?}");
            assert!(locate(&c.controller).is_some());
        }
    }
}
