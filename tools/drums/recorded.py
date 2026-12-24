"""Les kits enregistres du Sampler (Studio, Jazz) : du depot d'origine (CC0)
aux seize coups livres.

    python -I tools/drums/recorded.py <dossier des sources> <dossier de sortie>

La sortie est `crates/cp_drums/kits`. Les sources sont les fichiers cites par
son `SOURCES.txt`, nommes par la lettre de leur banque puis leur chemin
d'origine (« / » devient « __ », une espace « _ », sans virgule). Il faut
ffmpeg et numpy.

Un coup = quelques micros du meme geste, cales sur leur attaque (un micro
lointain arrive 2 a 9 ms apres), de meme polarite, melanges ; puis le depart
taille, la queue menee a zero, et le niveau de la place (les memes cibles que
`cp_drums::Role::level`).
"""
import os
import struct
import subprocess
import sys

import numpy as np

SR = 48000
B, V, C = "b__Samples__", "v__Samples__", "c__"
P = V + "perc__close__"
STRUCK = C + "Idiophones__Struck_Idiophones__"

# niveau percu (LUFS sur 100 ms), crete : cp_drums::Role::level
LEVEL = {
    "Kick": (-13, -4), "Snare": (-17.5, -4), "Clap": (-18.5, -4.5), "Rimshot": (-19.5, -4.5),
    "Low Tom": (-17.5, -5), "Mid Tom": (-17.5, -5), "High Tom": (-17.5, -5), "Rim": (-22.5, -5),
    "Conga": (-20, -5), "Cowbell": (-23.5, -6), "Closed Hat": (-27, -7), "Pedal Hat": (-28, -7),
    "Open Hat": (-25, -7), "Shaker": (-27, -7), "Tambourine": (-27, -7), "Crash": (-21, -5),
    "Ride": (-24.5, -7),
}


def tom(n, v):
    return [(f"{B}tom_{n}__center__cl__t{n}_vl{v}_rr1.flac", 1.0),
            (f"{B}tom_{n}__center__oh__t{n}_vl{v}_rr1.flac", 0.55)]


def rusty(piece, name, cl, oh):
    return [(f"{B}{piece}__cl__{name}.flac", cl), (f"{B}{piece}__oh__{name}.flac", oh)]


def jazz(name, piece, **mics):
    return [(f"{V}{m}__{piece}__{m}_{name}.flac", g) for m, g in mics.items()]


# coup : (micros et leur niveau, largeur (None : mono), duree au plus (s), demi-tons, passe-haut)
KITS = {
    "Studio": {
        "Kick": ([(B + "kick_24__kick__kick__k_vl12_rr1.flac", 1.0),
                  (B + "kick_24__kick__oh__k_vl12_rr1.flac", 0.2)], None, 0.6, 0, 42),
        "Rim": ([(B + "snare_14__sidestick__top__sn_ss_vl4_rr1.flac", 0.8),
                 (B + "snare_14__sidestick__oh__sn_ss_vl4_rr1.flac", 0.8)], None, 0.3, 0, 120),
        "Snare": ([(B + "snare_14__center__top__sn_center_vl9_rr1.flac", 1.0),
                   (B + "snare_14__center__btm__sn_center_vl9_rr1.flac", 0.55),
                   (B + "snare_14__center__oh__sn_center_vl9_rr1.flac", 0.6)], 0.6, 0.45, 0, 70),
        "Clap": ([(STRUCK + "Claps__Clap_rr1.wav", 1.0)], 0.8, 0.35, 0, 150),
        "Rimshot": ([(B + "snare_14__rimshot__top__sn_rims_vl5_rr1.flac", 1.0),
                     (B + "snare_14__rimshot__btm__sn_rims_vl5_rr1.flac", 0.4),
                     (B + "snare_14__rimshot__oh__sn_rims_vl5_rr1.flac", 0.6)], 0.6, 0.45, 0, 90),
        "Low Tom": (tom(18, 7), 0.6, 0.9, 0, 35),
        "Closed Hat": (rusty("hihat_14__cl", "ht_cl_vl5_rr1", 0.8, 1.0), 0.5, 0.3, 0, 300),
        "Conga": ([(C + "Membranophones__Struck_Membranophones__Conga__Conga_HitN_v2_rr1_Sum.wav", 1.0)],
                  None, 0.5, 0, 80),
        "Pedal Hat": (rusty("hihat_14__chik", "ht_chik_vl4_rr1", 1.0, 0.8), 0.5, 0.35, 0, 300),
        "Mid Tom": (tom(15, 6), 0.6, 0.8, 0, 45),
        "Open Hat": (rusty("hihat_14__open", "ht_open_vl5_rr1", 0.8, 1.0), 0.6, 1.4, 0, 300),
        "Cowbell": ([(STRUCK + "Cowbells__Cowbell1_Hit_v3_rr1_Mid.wav", 1.0)], None, 0.4, 0, 300),
        "Tambourine": ([(STRUCK + "Tambourine_2__Tamb2_Hit_v2_rr2_Mid.wav", 1.0)], 0.5, 0.35, 0, 800),
        "Crash": (rusty("crash_17__cr", "cr_vl4_rr1", 0.7, 1.0), 0.8, 2.6, 0, 200),
        # La peau de 14 pouces, trois demi-tons plus haut : 14 et 15 pouces
        # etaient presque a la meme note.
        "High Tom": (tom(14, 5), 0.6, 0.7, 3, 60),
        "Ride": (rusty("ride_22__rd", "rd_vl8_rr1", 0.8, 1.0), 0.6, 2.2, 0, 250),
    },
    "Jazz": {
        "Kick": (jazz("kick_snoff_vl4_rr1", "kick", kickmic=1.0, mid=0.6, oh=0.4), 0.5, 0.7, 0, 35),
        "Rim": (jazz("snare_crossstick_vl12", "snare", snaremic=0.5, mid=0.7, oh=1.0), 0.6, 0.3, 0, 120),
        "Snare": (jazz("snare_center_vl28", "snare", snaremic=0.7, mid=0.6, oh=1.0), 0.8, 0.5, 0, 80),
        "Clap": ([(STRUCK + "Claps__Clap_rr4.wav", 1.0)], 0.8, 0.35, 0, 150),
        "Rimshot": (jazz("snare_rimshot_vl8", "snare", snaremic=0.6, mid=0.6, oh=1.0), 0.8, 0.6, 0, 90),
        "Low Tom": (jazz("ltom_center_vl13", "ltom", mid=0.9, oh=1.0), 0.8, 1.0, 0, 50),
        "Closed Hat": (jazz("hh_closed_vl4_rr1", "hh", mid=0.5, oh=1.0), 0.7, 0.3, 0, 250),
        "Conga": ([(P + "conga__Conga_22_HitN_101_127_rr1_Close.wav", 1.0)], None, 0.5, 0, 80),
        "Pedal Hat": (jazz("hh_pedal_vl3_rr1", "hh", mid=0.7, oh=1.0), 0.7, 0.35, 0, 250),
        # La batterie n'a que deux toms : l'aigu, quatre demi-tons plus bas.
        "Mid Tom": (jazz("htom_center_vl13", "htom", mid=0.9, oh=1.0), 0.8, 0.9, -4, 60),
        "Open Hat": (jazz("hh_open_vl3_rr1", "hh", mid=0.5, oh=1.0), 0.7, 1.4, 0, 250),
        "Cowbell": ([(P + "cowbell__Cowbell1_Normal_v2_rr1_Close.wav", 1.0)], None, 0.4, 0, 300),
        "Shaker": ([(P + "shaker__LShaker_Shake1D_rr4_Close.wav", 1.0)], None, 0.3, 0, 800),
        "Crash": (jazz("crash_crash_vl3_rr1", "crash", mid=0.5, oh=1.0), 0.9, 2.8, 0, 150),
        "High Tom": (jazz("htom_center_vl13", "htom", mid=0.9, oh=1.0), 0.8, 0.8, 0, 70),
        "Ride": (jazz("ride_ride_vl3_rr1", "ride", mid=0.5, oh=1.0), 0.8, 2.4, 0, 200),
    },
}


# Ce qui monte lentement (une main, un pied) part plus pres de sa crete :
# frappe, le pad paraitrait en retard.
SOON = {("Jazz", "Shaker"): 0.3, ("Jazz", "Pedal Hat"): 0.2}


def read(path):
    r = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "f32le", "-ac", "2",
                        "-ar", str(SR), "-"], capture_output=True, check=True)
    return np.frombuffer(r.stdout, np.float32).reshape(-1, 2).astype(np.float64)


def band(x, gain):
    """`x` filtre par `gain(frequence)`, sans retard ni repliement du temps."""
    n = 1 << int(np.ceil(np.log2(len(x) + SR // 2)))
    f = np.fft.rfftfreq(n, 1 / SR)
    return np.fft.irfft(np.fft.rfft(x, n, axis=0) * gain(f)[:, None], n, axis=0)[:len(x)]


def attack(x, k):
    """Le premier echantillon a `k` fois la crete."""
    e = np.abs(x).max(axis=1)
    return int(np.argmax(e >= k * e.max()))


def loudness(x):
    """LUFS de la plus forte tranche de 100 ms (BS.1770)."""
    def k(f):
        z = np.exp(-2j * np.pi * f / SR)
        a = (1.53512485958697 - 2.69169618940638 * z + 1.19839281085285 * z * z) / \
            (1 - 1.69065929318241 * z + 0.73248077421585 * z * z)
        b = (1 - 2 * z + z * z) / (1 - 1.99004745483398 * z + 0.99007225036621 * z * z)
        return a * b
    # Un coup mono sort des deux enceintes.
    y = band(np.vstack([x, np.zeros((SR // 10, 2))]), k)
    e = np.concatenate([[0.0], np.cumsum((y ** 2).sum(axis=1))])
    w = SR // 10
    return -0.691 + 10 * np.log10((e[w:] - e[:-w]).max() / w)


def blend(src, mics, semis):
    out = None
    for name, g in mics:
        x = read(os.path.join(src, name))
        at = attack(x, 0.12)
        x = x[max(0, at - SR // 100):]
        if at < SR // 100:
            x = np.vstack([np.zeros((SR // 100 - at, 2)), x])
        x = x / np.abs(x).max() * g
        if out is None:
            out = x
            continue
        n = min(len(out), len(x))
        # Meme polarite, et le calage fin (une milliseconde) sur le melange.
        a = band(out[:SR // 10].mean(axis=1, keepdims=True), lambda f: 1 / (1 + (f / 1500) ** 4))[:, 0]
        b = band(x[:SR // 10].mean(axis=1, keepdims=True), lambda f: 1 / (1 + (f / 1500) ** 4))[:, 0]
        lags = range(-48, 49)
        m = min(len(a), len(b))
        score = [np.dot(a[48:m - 48], b[48 + d:m - 48 + d]) for d in lags]
        i = int(np.argmax(np.abs(score)))
        x = np.roll(x, -lags[i], axis=0) * np.sign(score[i])
        out = out[:n] + x[:n]
    if semis:
        k = 2 ** (semis / 12)
        x = band(out, lambda f: 1.0 * (f < 0.48 * SR / max(k, 1)))
        t = np.arange(int(len(x) / k)) * k
        out = np.stack([np.interp(t, np.arange(len(x)), x[:, c]) for c in (0, 1)], axis=1)
    return out


def master(x, width, cap, low, level, soon):
    x = band(x, lambda f: (f / low) ** 3 / np.sqrt(1 + (f / low) ** 6))
    mid, side = x.mean(axis=1), (x[:, 0] - x[:, 1]) / 2
    w = 0.0 if width is None else width
    x = np.stack([mid + w * side, mid - w * side], axis=1)
    x = x[max(0, attack(x, soon or 0.01) - 10):]
    rise = 96 if soon else 10
    e = np.abs(x).max(axis=1)
    end = min(len(x) - int(np.argmax(e[::-1] > e.max() * 0.003)), int(cap * SR))
    x = x[:end].copy()
    fade = max(end * 2 // 5 if end >= int(cap * SR) else end // 5, 240)
    x[-fade:] *= (0.5 + 0.5 * np.cos(np.pi * np.arange(1, fade + 1) / fade))[:, None]
    x[:rise] *= (np.arange(rise) / rise)[:, None]
    want, ceil = level
    x /= np.abs(x).max()
    # Un coup trop pointu pour atteindre son niveau : ses cretes
    # s'arrondissent, juste ce qu'il faut (6 dB au plus).
    for d in np.arange(0, 6.01, 0.25):
        k = 10 ** (d / 20)
        y = x if d == 0 else np.tanh(x * k) / np.tanh(k)
        g = min(want - loudness(y), ceil - 20 * np.log10(np.abs(y).max()))
        if loudness(y) + g > want - 0.05:
            break
    print(f"  arrondi {d:.2f} dB" if d else "", end="")
    return y * 10 ** (g / 20)


def write(path, x, mono):
    x = x[:, :1] if mono else x
    # Un bit de bruit triangulaire (graine fixe), sauf aux deux bouts, a zero.
    r = np.random.default_rng(1)
    tpdf = r.random(x.shape) - r.random(x.shape)
    q = np.round(x * 32767 + tpdf)
    q[0], q[-1] = 0, 0
    data = np.clip(q, -32768, 32767).astype("<i2").tobytes()
    ch = x.shape[1]
    # La marque de `cp_drums::wav` : une installation ne remplace que ce
    # qu'une autre a pose, jamais un fichier retouche.
    h = 0xCBF29CE484222325
    for b in data:
        h = (h ^ b) * 0x100000001B3 & 0xFFFFFFFFFFFFFFFF
    who = b"CP Studio kit 1 %016x\0" % h
    who += b"\0" * (len(who) % 2)
    info = struct.pack("<4sI4s4sI", b"LIST", 12 + len(who), b"INFO", b"ISFT", len(who)) + who
    head = struct.pack("<4sI4s4sIHHIIHH", b"RIFF", 36 + len(info) + len(data), b"WAVE", b"fmt ",
                       16, 1, ch, SR, SR * ch * 2, ch * 2, 16)
    head += info + struct.pack("<4sI", b"data", len(data))
    with open(path, "wb") as f:
        f.write(head + data)


def main(src, out):
    os.makedirs(out, exist_ok=True)
    total = 0
    for kit, pads in KITS.items():
        os.makedirs(os.path.join(out, kit), exist_ok=True)
        for pad, (mics, width, cap, semis, low) in pads.items():
            x = master(blend(src, mics, semis), width, cap, low, LEVEL[pad],
                       SOON.get((kit, pad)))
            path = os.path.join(out, kit, pad + ".wav")
            write(path, x, width is None)
            total += os.path.getsize(path)
            print(f"{kit:7} {pad:11} {len(x) / SR * 1000:6.0f} ms  crete "
                  f"{20 * np.log10(np.abs(x).max()):6.1f}  niveau {loudness(x):6.1f}")
    print(f"{total / 1e6:.2f} Mo")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
