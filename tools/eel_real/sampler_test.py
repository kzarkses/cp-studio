#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""LE CP SAMPLER JOUE PAR LE VRAI EEL2 (eelrun), sur des sons dont on connait
chaque echantillon.

Ce que ca prouve : la boite aux lettres se lit (chemin relatif -> Data/),
un pad charge joue sa matiere au bit pres depuis la note, a la hauteur
demandee (Tune, plage chromatique), a l'envers, sur sa plage ; l'enveloppe
(release au relacher, rampe de fin), l'etouffement, la sortie choisie, la
velocite, CC 120 ; le chargement par morceaux ne coupe pas ce qui joue ; une
boite reecrite ne recharge que les pads qui changent.

Ce que ca ne prouve pas : REAPER lui-meme (la resolution des chemins
relatifs, @serialize, les parametres vus par l'API). L'auto-test de CP
Studio s'en charge.

Usage : python tools/eel_real/sampler_test.py   (eelrun construit par
tools/eel_real/build.cmd, dans %TEMP%\\cp_eel_real). Il travaille dans un
dossier temporaire, jamais dans le depot.
"""

import array
import math
import os
import struct
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
JSFX = os.path.join(ROOT, "crates", "cp_module", "src", "cp_sampler.jsfx")
EELRUN = os.environ.get("EELRUN") or os.path.join(
    os.environ.get("TEMP", tempfile.gettempdir()), "cp_eel_real", "eelrun.exe")

SR = 48000
KID = 777
fails = 0


def check(ok, what):
    global fails
    print(("OK   " if ok else "FAIL ") + what)
    if not ok:
        fails += 1


def write_wav(path, frames, nch, sr):
    """frames : liste de tuples (un echantillon par canal), flottant 32 bits."""
    data = b"".join(struct.pack("<" + "f" * nch, *f) for f in frames)
    fmt = struct.pack("<HHIIHH", 3, nch, sr, sr * nch * 4, nch * 4, 32)
    body = b"WAVE" + b"fmt " + struct.pack("<I", len(fmt)) + fmt + b"data" + struct.pack("<I", len(data)) + data
    with open(path, "wb") as f:
        f.write(b"RIFF" + struct.pack("<I", len(body)) + body)


def f32(x):
    return struct.unpack("<f", struct.pack("<f", x))[0]


class Kit:
    def __init__(self, work):
        self.work = work
        self.data = os.path.join(work, "Data") + os.sep
        os.makedirs(os.path.join(self.data, "CP_Studio", "sampler"), exist_ok=True)
        self.n = 0

    def mailbox(self, pads, kid=KID, rev=None):
        p = os.path.join(self.data, "CP_Studio", "sampler", f"{kid}.txt")
        if rev is not None:
            os.makedirs(p[:-4], exist_ok=True)
            p = os.path.join(p[:-4], f"{rev}.txt")
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            for i, path in sorted(pads.items()):
                f.write(f"{i} {path}\n")

    def run(self, lines, nch=4):
        """Joue un scenario ; rend (canaux, curseurs imprimes)."""
        self.n += 1
        scen = os.path.join(self.work, f"s{self.n}.txt")
        out = os.path.join(self.work, f"o{self.n}.raw")
        head = [f"srate {SR}", "block 512", f"data {self.data}", f"set 1 {KID}"]
        with open(scen, "w", encoding="utf-8", newline="\n") as f:
            f.write("\n".join(head + lines + [f"dump {out} {nch}"]) + "\n")
        r = subprocess.run([EELRUN, JSFX, scen], cwd=self.work, capture_output=True, text=True)
        if "ok frames" not in r.stdout:
            print(r.stdout, r.stderr)
            raise SystemExit("eelrun a echoue")
        sl = {}
        for ln in r.stdout.splitlines():
            if ln.startswith("slider "):
                a, b = ln[7:].split(" = ")
                sl.setdefault(int(a), []).append(float(b))
        a = array.array("d")
        with open(out, "rb") as f:
            a.frombytes(f.read())
        chans = [a[c::nch] for c in range(nch)]
        return chans, sl


def pad_slider(p, k):
    return 5 + p * 15 + k


def main():
    if not os.path.exists(EELRUN):
        print(f"eelrun introuvable ({EELRUN}) : tools/eel_real/build.cmd")
        return 2
    work = tempfile.mkdtemp(prefix="cp_sampler_test_")
    kit = Kit(work)
    # A : une rampe mono, chaque echantillon distinct (la position se lit).
    na = 4800
    ramp = [f32(0.1 + 0.8 * k / na) for k in range(na)]
    pa = os.path.join(work, "ramp.wav")
    write_wav(pa, [(v,) for v in ramp], 1, SR)
    # B : un sinus stereo a 44,1 kHz (une autre frequence), droite = -gauche.
    nb = 44100
    pb = os.path.join(work, "sine441.wav")
    write_wav(pb, [(f32(0.5 * math.sin(2 * math.pi * 441 * k / 44100)),
                    f32(-0.5 * math.sin(2 * math.pi * 441 * k / 44100))) for k in range(nb)], 2, 44100)
    # C : long (3 s), pour le chargement par morceaux.
    nc = 3 * SR
    pc = os.path.join(work, "long.wav")
    write_wav(pc, [(f32(0.25),) for _ in range(nc)], 1, SR)

    rel = int(0.030 * SR)   # release par defaut : 30 ms = rampe de fin d'un one-shot
    T = 4096

    def load(pads, extra=()):
        kit.mailbox(pads)
        return list(extra) + ["set 2 1", "run 2048"]

    # 1. La boite se lit, le pad charge joue sa matiere au bit pres.
    ch, sl = kit.run(load({0: pa}) + ["print 245 251", f"note {T} 36 127", "run 12000"])
    check(sl.get(245) == [1.0], f"la boite aux lettres charge le pad 1 (charges {sl.get(245)})")
    check(sl.get(251) == [1.0], f"la boite est relue au compteur ({sl.get(251)})")
    L = ch[0]
    check(all(L[k] == 0 for k in range(T)), "rien avant la note")
    body = na - rel
    exact = all(abs(L[T + k] - ramp[k]) < 1e-12 for k in range(body))
    check(exact, "la note joue la matiere au bit pres, depuis son frame")
    tail = [L[T + body + k] / ramp[body + k] for k in range(rel)]
    check(all(tail[k + 1] < tail[k] for k in range(rel - 1)) and tail[-1] < 0.01,
          f"la fin descend en rampe jusqu'a zero ({tail[0]:.3f} -> {tail[-1]:.4f})")
    check(all(L[T + na + k] == 0 for k in range(100)), "puis silence")
    check(all(abs(ch[1][k] - L[k]) < 1e-15 for k in range(len(L))), "mono : la droite egale la gauche (pan centre)")

    # 2. Tune +12 : l'octave, deux fois plus vite.
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 5)} 12", f"note {T} 36 127", "run 8000"])
    L = ch[0]
    check(all(abs(L[T + k] - ramp[2 * k]) < 1e-12 for k in range(na // 2 - rel)),
          "Tune +12 : un echantillon sur deux")

    # 3. A l'envers.
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 14)} 1", f"note {T} 36 127", "run 9000"])
    L = ch[0]
    # Un depart au milieu du son se raccorde en 3 ms, puis c'est la matiere.
    join = int(0.003 * SR) + 1
    check(L[T] == 0 and all(abs(L[T + k] - ramp[na - 1 - k]) < 1e-12 for k in range(join, na - rel)),
          "Reverse : la matiere de la fin au debut, sans marche au depart")

    # 4. La plage (Start 0,25, End 0,75).
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 6)} 0.25", f"set {pad_slider(0, 7)} 0.75",
                                    f"note {T} 36 127", "run 9000"])
    L = ch[0]
    a0, b0 = na // 4, 3 * na // 4
    check(L[T] == 0 and all(abs(L[T + k] - ramp[a0 + k]) < 1e-12 for k in range(join, (b0 - a0) - rel)),
          "la plage : de Start a End, sans marche au depart")
    check(all(L[T + (b0 - a0) + k] == 0 for k in range(50)), "et rien au-dela de End")

    # 5. Jeu tenu (Gate) : le relacher eteint en Release (10 ms).
    r10 = int(0.010 * SR)
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 14)} 2", f"set {pad_slider(0, 11)} 10",
                                    f"note {T} 36 127", f"off {T + 1000} 36", "run 9000"])
    L = ch[0]
    check(all(abs(L[T + k] - ramp[k]) < 1e-12 for k in range(1000)), "tenu : la matiere jusqu'au relacher")
    g = [L[T + 1000 + k] / ramp[1000 + k] for k in range(r10)]
    check(abs(g[0] - (1 - 1 / r10)) < 1e-9 and g[-1] < 0.01, f"le release descend en {r10} frames ({g[0]:.4f} -> {g[-1]:.4f})")
    check(all(L[T + 1000 + r10 + 1 + k] == 0 for k in range(100)), "puis silence")

    # 6. L'etouffement : le pad 2 eteint le pad 1 du meme groupe en 5 ms.
    ch, _ = kit.run(load({0: pa, 1: pa}) + [f"set {pad_slider(0, 12)} 1", f"set {pad_slider(1, 12)} 1",
                                           f"note {T} 36 127", f"note {T + 1000} 37 127", "run 9000"])
    L = ch[0]
    f5 = int(0.005 * SR)
    check(all(abs(L[T + 1000 + f5 + 2 + k] - ramp[f5 + 2 + k]) < 1e-12 for k in range(2000)),
          "Choke : 5 ms apres le pad 2, seul le pad 2 sonne")

    # 7. La sortie 2 (canaux 3-4) ; la velocite.
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 13)} 1", f"note {T} 36 64", "run 9000"])
    check(all(v == 0 for v in ch[0]) and all(v == 0 for v in ch[1]), "Out 2 : rien sur 1-2")
    check(all(abs(ch[2][T + k] - ramp[k] * 64 / 127) < 1e-12 for k in range(na - rel)),
          "Out 2 : la matiere sur 3-4, a la velocite 64/127")

    # 8. Chromatique : plage 0-127, racine 60 ; 72 = l'octave, 48 = l'octave basse.
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 0)} 0", f"set {pad_slider(0, 1)} 127",
                                    f"set {pad_slider(0, 2)} 60", f"note {T} 72 127", "run 9000"])
    L = ch[0]
    check(all(abs(L[T + k] - ramp[2 * k]) < 1e-12 for k in range(na // 2 - rel)), "chromatique : 72 joue l'octave")
    ch, _ = kit.run(load({0: pa}) + [f"set {pad_slider(0, 0)} 0", f"set {pad_slider(0, 1)} 127",
                                    f"set {pad_slider(0, 2)} 60", f"note {T} 48 127", "run 14000"])
    L = ch[0]
    check(all(abs(L[T + 2 * k] - ramp[k]) < 1e-12 for k in range(1, na - rel - 2)),
          "chromatique : 48 joue l'octave basse (un frame sur deux exact)")
    mid = L[T + 2 * 100 + 1]
    check(min(ramp[100], ramp[101]) < mid < max(ramp[100], ramp[101]), "et interpole entre deux")

    # 9. Un sinus stereo a 44,1 kHz : sa duree a 48 kHz, ses deux canaux.
    ch, _ = kit.run(load({0: pb}) + [f"set {pad_slider(0, 11)} 1", f"note {T} 36 127", "run 52000"])
    L, R = ch[0], ch[1]
    last = max(k for k in range(len(L)) if abs(L[k]) > 1e-9)
    check(abs((last - T) - SR) < 3, f"44,1 kHz joue en 1 s a 48 kHz ({last - T} frames)")
    check(all(abs(R[k] + L[k]) < 1e-9 for k in range(T, T + 40000)), "stereo : la droite est la sienne")

    # 10. Le chargement par morceaux : le pad 1 joue pendant que le pad 2 (3 s)
    # se charge, sans un echantillon de change. Une autre boite (un autre
    # numero de kit) tient la nouvelle liste : la boite d'un scenario est
    # ecrite avant qu'il tourne.
    kit.mailbox({0: pa}, 801)
    kit.mailbox({0: pa, 1: pc}, 802)
    ch, sl = kit.run(["set 1 801", "set 2 1", "run 2048", f"note {T} 36 127", f"run {T + 100 - 2048}",
                      "set 1 802", "set 2 2", "run 512", "print 245 247", "run 5000", "print 245 247"])
    check(sl.get(245, [0])[0] == 1.0 and 2.0 < sl.get(247, [0])[0] < 3.0,
          f"le pad 2 se charge par morceaux (charges {sl.get(245)}, en cours {sl.get(247)})")
    check(sl.get(245, [0, 0])[1] == 3.0, f"puis il est charge ({sl.get(245)})")
    L = ch[0]
    check(all(abs(L[T + k] - ramp[k]) < 1e-12 for k in range(na - rel)),
          "le pad 1 joue au bit pres pendant le chargement du pad 2")

    # 11. Une boite relue ne recharge que ce qui change : le pad 1 qui joue
    # n'est pas coupe.
    kit.mailbox({0: pa}, 803)
    ch, _ = kit.run(["set 1 801", "set 2 1", "run 2048", f"note {T} 36 127", f"run {T + 500 - 2048}",
                     "set 1 803", "set 2 2", "run 6000"])
    L = ch[0]
    check(all(abs(L[T + k] - ramp[k]) < 1e-12 for k in range(na - rel)),
          "la meme liste relue ne coupe pas le pad qui joue")

    # 12. CC 120 : tout se tait en 5 ms.
    ch, _ = kit.run(load({0: pa}) + [f"note {T} 36 127", f"cc {T + 1000} 120 0", "run 9000"])
    L = ch[0]
    check(all(L[T + 1000 + f5 + 2 + k] == 0 for k in range(500)), "CC 120 : silence en 5 ms")

    # 13. Mute, puis Solo d'un autre pad.
    ch, _ = kit.run(load({0: pa, 1: pa}) + [f"set {pad_slider(0, 14)} 8", f"note {T} 36 127", "run 9000"])
    check(all(v == 0 for v in ch[0]), "Mute : le pad ne joue pas")
    ch, _ = kit.run(load({0: pa, 1: pa}) + [f"set {pad_slider(1, 14)} 16", f"note {T} 36 127", "run 9000"])
    check(all(v == 0 for v in ch[0]), "Solo d'un autre pad : celui-ci se tait")

    # 14. Un chemin illisible : le pad le dit (erreurs), rien ne sonne.
    ch, sl = kit.run(load({0: os.path.join(work, "absent.wav")}) + ["print 245 248", f"note {T} 36 127", "run 6000"])
    check(sl.get(245) == [0.0] and sl.get(248) == [1.0], f"un fichier absent : pad vide, erreur ({sl.get(245)}, {sl.get(248)})")
    check(all(v == 0 for v in ch[0]), "et rien ne sonne")

    # 15. Un son d'usine (chemin relatif) fait apres coup : l'effet le
    # redemande de lui-meme, sans que le compteur bouge. Un chemin entier, non
    # (un disque reseau absent retiendrait le fil audio).
    late = Kit(os.path.join(work, "late"))
    for k in (kit, late):
        k.mailbox({0: "CP_Studio/sampler/factory/X/Kick.wav", 1: os.path.join(work, "absent.wav")}, 804)
    there = os.path.join(late.data, "CP_Studio", "sampler", "factory", "X")
    os.makedirs(there, exist_ok=True)
    write_wav(os.path.join(there, "Kick.wav"), [(v,) for v in ramp], 1, SR)
    ch, sl = kit.run(["set 1 804", "set 2 1", f"run {3 * SR}", "print 245 248", f"data {late.data}",
                      f"run {3 * SR}", "print 245 248", f"note {6 * SR + 512} 36 127", "run 6000"])
    check(sl.get(245) == [0.0, 1.0] and sl.get(248) == [3.0, 2.0],
          f"un son d'usine fait apres coup se charge seul ({sl.get(245)}, erreurs {sl.get(248)})")
    check(any(v != 0 for v in ch[0]), "et il sonne")

    # 16. Une annulation apres deux kits : REAPER garde l'etat de l'effet a la
    # fin du geste, AVANT que l'effet ait lu sa boite (@block n'a pas encore
    # tourne). Rendre cet etat relit la boite : celle de CE compteur, pas la
    # derniere ecrite.
    first, second = Kit(os.path.join(work, "one")), Kit(os.path.join(work, "two"))
    for k in (first, second):
        k.mailbox({0: pa}, 805, 1)
    first.mailbox({0: pa}, 805)
    second.mailbox({1: pb}, 805)
    second.mailbox({1: pb}, 805, 2)
    state = os.path.join(work, "etat.bin")
    ch, sl = kit.run(["set 1 805", f"data {first.data}", "run 512", "set 2 1", f"save {state}", f"run {SR}",
                      "print 245", f"data {second.data}", "set 2 2", f"run {SR}", "print 245",
                      "set 2 1", f"load {state}", f"run {SR}", "print 245 248"])
    check(sl.get(245) == [1.0, 2.0, 1.0] and sl.get(248) == [0.0],
          f"une annulation rend les sons du kit d'avant ({sl.get(245)}, erreurs {sl.get(248)})")

    print("PASS" if fails == 0 else f"FAIL ({fails})")
    return 0 if fails == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
