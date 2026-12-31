//! LE SON DE WINDOWS, vu par un programme qui le surveille : ce qui joue
//! ([`Output::peak`]), la vitesse a laquelle Windows avale le son ([`Probe`]),
//! et qui tient un micro ([`Mic`]).
//!
//! La mesure est un flux de silence : Windows y puise au rythme ou il sert la
//! carte son. Une seconde de carte a 44 100 Hz doit lui en prendre 44 100
//! echantillons, ni plus, ni moins.
//!
//! Tout se passe sur UN fil : celui qui a appele [`Outputs::new`].

use std::ffi::c_void;
use std::ptr::null_mut;

type Raw = *mut c_void;
type HResult = i32;

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

/// L'identifiant ecrit d'un trait, comme dans les en-tetes de Windows.
const fn guid(v: u128) -> Guid {
    Guid {
        d1: (v >> 96) as u32,
        d2: (v >> 80) as u16,
        d3: (v >> 64) as u16,
        d4: (v as u64).to_be_bytes(),
    }
}

const CLSID_ENUMERATOR: Guid = guid(0xBCDE0395_E52F_467C_8E3D_C4579291692E);
const IID_ENUMERATOR: Guid = guid(0xA95664D2_9614_4F35_A746_DE8DB63617E6);
const IID_CLIENT: Guid = guid(0x1CB9AD4C_DBFA_4C32_B178_C2F568A703B2);
const IID_RENDER: Guid = guid(0xF294ACFC_3146_4483_A7BF_ADDCA7C260E2);
const IID_SESSIONS: Guid = guid(0x77AA99A0_1BD6_484F_8BC7_2C654C9A9B6F);
const IID_SESSION: Guid = guid(0xBFB7FF88_7239_4FC9_8FA2_07C950BE9C6D);
const IID_METER: Guid = guid(0xC02216F6_8C67_4B5B_9D00_D008E73E0064);

const CLSCTX_ALL: u32 = 23;
const DEVICE_ACTIVE: u32 = 1;
const RENDER: i32 = 0;
const CAPTURE: i32 = 1;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(r: Raw, how: u32) -> HResult;
    fn CoCreateInstance(
        class: *const Guid,
        outer: Raw,
        ctx: u32,
        iid: *const Guid,
        out: *mut Raw,
    ) -> HResult;
    fn CoTaskMemFree(p: Raw);
}

/// Un objet COM tenu, relache quand il tombe.
struct Com(Raw);

impl Com {
    /// La fonction `i` de sa table.
    ///
    /// # Safety
    /// `F` est la signature de cette fonction, `this` compris.
    unsafe fn at<F: Copy>(&self, i: usize) -> F {
        // SAFETY: un objet COM commence par l'adresse de sa table ; l'appelant
        // repond de l'indice et de la signature.
        unsafe {
            let table = *(self.0 as *const *const Raw);
            *(table.add(i) as *const F)
        }
    }

    /// Une fonction `HRESULT f(this, uint* out)` : le nombre rendu.
    ///
    /// # Safety
    /// La fonction `i` a cette signature.
    unsafe fn u32_at(&self, i: usize) -> Result<u32, HResult> {
        let mut n = 0u32;
        // SAFETY: promis par l'appelant ; `n` est a nous.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw, *mut u32) -> HResult = self.at(i);
            f(self.0, &mut n)
        };
        if r < 0 { Err(r) } else { Ok(n) }
    }

    /// Une fonction `HRESULT f(this, void** out)` : l'objet rendu.
    ///
    /// # Safety
    /// La fonction `i` a cette signature.
    unsafe fn com_at(&self, i: usize) -> Result<Com, HResult> {
        let mut p = null_mut();
        // SAFETY: promis par l'appelant ; `p` est a nous.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw, *mut Raw) -> HResult = self.at(i);
            f(self.0, &mut p)
        };
        made(r, p)
    }

    /// Une fonction `HRESULT f(this)`.
    ///
    /// # Safety
    /// La fonction `i` a cette signature.
    unsafe fn plain(&self, i: usize) -> Result<(), HResult> {
        // SAFETY: promis par l'appelant.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw) -> HResult = self.at(i);
            f(self.0)
        };
        if r < 0 { Err(r) } else { Ok(()) }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: `Release` est la troisieme fonction de tout objet COM ; la
        // reference est la notre, rendue une fois.
        unsafe {
            let f: unsafe extern "system" fn(Raw) -> u32 = self.at(2);
            f(self.0);
        }
    }
}

fn made(r: HResult, p: Raw) -> Result<Com, HResult> {
    if r < 0 {
        Err(r)
    } else if p.is_null() {
        Err(-1)
    } else {
        Ok(Com(p))
    }
}

/// Une sortie audio de Windows, ouverte pour lire son niveau.
pub struct Output {
    /// Son nom technique (`{0.0.0.00000000}.{...}`).
    pub id: String,
    device: Com,
    meter: Com,
}

impl Output {
    /// Le niveau qui sort en ce moment (0 : rien). Une erreur : la sortie
    /// n'existe plus sous cette forme, il faut la rouvrir.
    pub fn peak(&self) -> Result<f32, i32> {
        let mut v = 0.0f32;
        // SAFETY: IAudioMeterInformation::GetPeakValue(float*), la fonction 3.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw, *mut f32) -> HResult = self.meter.at(3);
            f(self.meter.0, &mut v)
        };
        if r < 0 { Err(r) } else { Ok(v) }
    }
}

fn activate(device: &Com, iid: &Guid) -> Result<Com, HResult> {
    let mut p = null_mut();
    // SAFETY: IMMDevice::Activate(iid, contexte, parametres, sortie), la
    // fonction 3 ; aucun parametre pour ces objets.
    let r = unsafe {
        let f: unsafe extern "system" fn(Raw, *const Guid, u32, Raw, *mut Raw) -> HResult =
            device.at(3);
        f(device.0, iid, CLSCTX_ALL, null_mut(), &mut p)
    };
    made(r, p)
}

/// Les sorties branchees et actives.
pub struct Outputs {
    root: Com,
}

impl Outputs {
    /// `None` : le son de Windows n'est pas pret.
    pub fn new() -> Option<Outputs> {
        let mut p = null_mut();
        // SAFETY: ce fil passe en COM libre (deja fait : sans effet) ; les
        // identifiants vivent pour toujours, la sortie est a nous.
        let r = unsafe {
            CoInitializeEx(null_mut(), 0);
            CoCreateInstance(
                &CLSID_ENUMERATOR,
                null_mut(),
                CLSCTX_ALL,
                &IID_ENUMERATOR,
                &mut p,
            )
        };
        made(r, p).ok().map(|root| Outputs { root })
    }

    fn devices(&self, way: i32) -> Result<Vec<(String, Com)>, HResult> {
        let mut p = null_mut();
        // SAFETY: IMMDeviceEnumerator::EnumAudioEndpoints(sens, etats,
        // sortie), la fonction 3.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw, i32, u32, *mut Raw) -> HResult = self.root.at(3);
            f(self.root.0, way, DEVICE_ACTIVE, &mut p)
        };
        let all = made(r, p)?;
        // SAFETY: IMMDeviceCollection::GetCount(uint*), la fonction 3.
        let n = unsafe { all.u32_at(3) }?;
        let mut v = Vec::new();
        for i in 0..n {
            let mut p = null_mut();
            // SAFETY: IMMDeviceCollection::Item(rang, sortie), la fonction 4.
            let r = unsafe {
                let f: unsafe extern "system" fn(Raw, u32, *mut Raw) -> HResult = all.at(4);
                f(all.0, i, &mut p)
            };
            let Ok(d) = made(r, p) else { continue };
            if let Some(id) = id_of(&d) {
                v.push((id, d));
            }
        }
        Ok(v)
    }

    /// Les noms techniques des sorties, sans les ouvrir.
    pub fn ids(&self) -> Result<Vec<String>, i32> {
        Ok(self.devices(RENDER)?.into_iter().map(|d| d.0).collect())
    }

    /// Ouvre celles qu'on ne tient pas deja.
    pub fn open(&self, but: &[String]) -> Result<Vec<Output>, i32> {
        Ok(self
            .devices(RENDER)?
            .into_iter()
            .filter(|(id, _)| !but.contains(id))
            .filter_map(|(id, device)| {
                let meter = activate(&device, &IID_METER).ok()?;
                Some(Output { id, device, meter })
            })
            .collect())
    }
}

/// Une entree audio de Windows, ouverte pour savoir qui l'ecoute.
pub struct Mic {
    device: Com,
}

impl Outputs {
    /// Les entrees branchees et actives.
    pub fn mics(&self) -> Result<Vec<Mic>, i32> {
        Ok(self
            .devices(CAPTURE)?
            .into_iter()
            .map(|(_, device)| Mic { device })
            .collect())
    }
}

impl Mic {
    /// Les programmes qui l'ecoutent en ce moment (leurs numeros). La liste
    /// de Windows est figee quand on l'ouvre : une neuve a chaque fois.
    pub fn users(&self) -> Result<Vec<u32>, i32> {
        const ACTIVE: u32 = 1;
        let sessions = activate(&self.device, &IID_SESSIONS)?;
        // SAFETY: IAudioSessionManager2::GetSessionEnumerator(sortie), la
        // fonction 5 ; puis IAudioSessionEnumerator::GetCount(int*), la 3.
        let (all, n) = unsafe {
            let all = sessions.com_at(5)?;
            let n = all.u32_at(3)?;
            (all, n)
        };
        let mut v = Vec::new();
        for i in 0..n {
            let mut p = null_mut();
            // SAFETY: IAudioSessionEnumerator::GetSession(rang, sortie), la
            // fonction 4.
            let r = unsafe {
                let f: unsafe extern "system" fn(Raw, i32, *mut Raw) -> HResult = all.at(4);
                f(all.0, i as i32, &mut p)
            };
            let Ok(s) = made(r, p) else { continue };
            // SAFETY: IAudioSessionControl::GetState(etat*), la fonction 3.
            if unsafe { s.u32_at(3) } != Ok(ACTIVE) {
                continue;
            }
            let mut p = null_mut();
            // SAFETY: QueryInterface(iid, sortie), la fonction 0 de tout objet
            // COM ; puis IAudioSessionControl2::GetProcessId(uint*), la 14.
            let pid = unsafe {
                let f: unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> HResult = s.at(0);
                let r = f(s.0, &IID_SESSION, &mut p);
                made(r, p).and_then(|s| s.u32_at(14))
            };
            v.extend(pid);
        }
        Ok(v)
    }
}

fn id_of(device: &Com) -> Option<String> {
    let mut p: *mut u16 = null_mut();
    // SAFETY: IMMDevice::GetId(wchar_t**), la fonction 5 : une chaine terminee
    // par zero, que l'appelant libere.
    unsafe {
        let f: unsafe extern "system" fn(Raw, *mut *mut u16) -> HResult = device.at(5);
        if f(device.0, &mut p) < 0 || p.is_null() {
            return None;
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Some(s)
    }
}

/// Un flux de silence ouvert sur une sortie : Windows y puise au rythme ou il
/// la sert. Il n'apparait pas dans le melangeur de volume.
pub struct Probe {
    client: Com,
    render: Com,
    size: u32,
    written: u64,
    /// Ce que Windows doit y puiser en une seconde.
    pub rate: u32,
}

impl Probe {
    /// Deux secondes d'avance : on ne la remplit qu'une fois par seconde.
    const AHEAD_100NS: i64 = 20_000_000;

    pub fn open(o: &Output) -> Result<Probe, i32> {
        /// Pas de volume garde, session cachee et oubliee des la fin.
        const FLAGS: u32 = 0x0008_0000 | 0x1000_0000 | 0x2000_0000;
        type Init =
            unsafe extern "system" fn(Raw, i32, u32, i64, i64, *const u8, *const Guid) -> HResult;
        let client = activate(&o.device, &IID_CLIENT)?;
        let mut mix: *mut u8 = null_mut();
        // SAFETY: IAudioClient::GetMixFormat(WAVEFORMATEX**), la fonction 8 ;
        // la frequence est a l'octet 4 de WAVEFORMATEX. Puis Initialize
        // (partage, drapeaux, duree, periode, format, session), la fonction 3.
        // Le format est libere apres.
        let rate = unsafe {
            let f: unsafe extern "system" fn(Raw, *mut *mut u8) -> HResult = client.at(8);
            let r = f(client.0, &mut mix);
            if r < 0 || mix.is_null() {
                return Err(r);
            }
            let rate = (mix.add(4) as *const u32).read_unaligned();
            let f: Init = client.at(3);
            let r = f(
                client.0,
                0,
                FLAGS,
                Probe::AHEAD_100NS,
                0,
                mix,
                std::ptr::null(),
            );
            CoTaskMemFree(mix.cast());
            if r < 0 {
                return Err(r);
            }
            rate
        };
        // SAFETY: IAudioClient::GetBufferSize(uint*), la fonction 4.
        let size = unsafe { client.u32_at(4) }?;
        let mut p = null_mut();
        // SAFETY: IAudioClient::GetService(iid, sortie), la fonction 14.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw, *const Guid, *mut Raw) -> HResult = client.at(14);
            f(client.0, &IID_RENDER, &mut p)
        };
        let mut s = Probe {
            render: made(r, p)?,
            client,
            size,
            written: 0,
            rate,
        };
        s.fill(size)?;
        // SAFETY: IAudioClient::Start(), la fonction 10.
        unsafe { s.client.plain(10) }?;
        Ok(s)
    }

    /// Ajoute `n` echantillons de silence.
    fn fill(&mut self, n: u32) -> Result<(), i32> {
        const SILENT: u32 = 2;
        if n == 0 {
            return Ok(());
        }
        let mut p: *mut u8 = null_mut();
        // SAFETY: IAudioRenderClient::GetBuffer(n, octets**), la fonction 3,
        // puis ReleaseBuffer(n, drapeaux), la fonction 4. « Silence » : Windows
        // n'y lit rien, on n'y ecrit rien.
        let r = unsafe {
            let f: unsafe extern "system" fn(Raw, u32, *mut *mut u8) -> HResult = self.render.at(3);
            let r = f(self.render.0, n, &mut p);
            if r < 0 {
                return Err(r);
            }
            let f: unsafe extern "system" fn(Raw, u32, u32) -> HResult = self.render.at(4);
            f(self.render.0, n, SILENT)
        };
        if r < 0 {
            return Err(r);
        }
        self.written += n as u64;
        Ok(())
    }

    /// Ce que Windows a puise depuis l'ouverture ; remet le plein.
    pub fn eaten(&mut self) -> Result<u64, i32> {
        // SAFETY: IAudioClient::GetCurrentPadding(uint*), la fonction 6.
        let left = unsafe { self.client.u32_at(6) }?;
        let eaten = self.written - left as u64;
        self.fill(self.size.saturating_sub(left))?;
        Ok(eaten)
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        // SAFETY: IAudioClient::Stop(), la fonction 11.
        let _ = unsafe { self.client.plain(11) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_are_laid_out_like_windows_does() {
        let g = IID_METER;
        assert_eq!((g.d1, g.d2, g.d3), (0xC02216F6, 0x8C67, 0x4B5B));
        assert_eq!(g.d4, [0x9D, 0x00, 0xD0, 0x08, 0xE7, 0x3E, 0x00, 0x64]);
    }
}
