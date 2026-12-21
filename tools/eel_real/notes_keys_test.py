#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""LES ENVELOPPES ENV 1-4 DU JSFX « FX Constellation - Notes » ET LE JSFX
« FX Constellation - Keys », joues par le vrai EEL2 (eelrun).

Ce que ca prouve :
- chaque enveloppe suit, au bout de chaque bloc, une reference qui avance
  ECHANTILLON PAR ECHANTILLON selon la loi de l'ampli de CP Source
  (cp_source/src/engine.rs : retard, attaque lineaire, maintien, chute et
  relachement de constante t/4, le palier qui glisse, extinction sous 1e-5),
  sur des scenarios tires au hasard (notes, pedale, CC 120 / 123, clavier
  de la fenetre, tailles de bloc de 32 a 1024) ;
- des durees connues : une attaque de 0,1 s est a mi-hauteur a 50 ms, une
  attaque calee de 4 x 1/16 a 120 BPM dure 0,5 s, ENV 1 copiee d'un ampli de
  CP Source (v = 0,3, 1/8) dure 5 x 1/8 ; la mesure suit ts_num / ts_denom ;
- la refrappe part du niveau courant, le relachement attend la derniere
  touche et la pedale, CC 120 tait tout en 5 ms ;
- le MIDI de la piste ressort tel quel, et les sources de note marchent
  toujours ;
- Keys : une note a l'arete montante, sa fin a l'arete descendante, un
  glissando sous un gate tenu, le canal, a l'echantillon 0, le MIDI de la
  piste intact.

Ce que ca ne prouve pas : REAPER lui-meme (la lecture des curseurs par les
liens, le moment ou REAPER les lit). L'auto-test de CP Studio s'en charge.

Usage : python tools/eel_real/notes_keys_test.py   (eelrun construit par
tools/eel_real/build.cmd, dans %TEMP%\\cp_eel_real, ou la variable EELRUN).
Il travaille dans un dossier temporaire, jamais dans le depot.
"""

import math
import os
import random
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
FXDIR = os.path.join(ROOT, "crates", "cp_module", "src", "fxc_jsfx")
NOTES = os.path.join(FXDIR, "FX Constellation - Notes.jsfx")
KEYS = os.path.join(FXDIR, "FX Constellation - Keys.jsfx")
EELRUN = os.environ.get("EELRUN") or os.path.join(
    os.environ.get("TEMP", tempfile.gettempdir()), "cp_eel_real", "eelrun.exe"
)

SR = 48000
fails = 0


def check(ok, what):
    global fails
    print(("OK   " if ok else "FAIL ") + what)
    if not ok:
        fails += 1


# Le curseur (1..) du champ k de l'enveloppe n (0..3) : indice 13 + 8 n + k.
def sl(n, k):
    return 14 + 8 * n + k


OUT = [sl(n, 7) for n in range(4)]
FIELDS = ["dly", "atk", "hld", "dec", "sus", "rel", "syn"]
DEFAULTS = [
    dict(dly=0, atk=0.00104, hld=0, dec=0.136, sus=0.7, rel=0.079125, syn=0),
    dict(dly=0, atk=0.001, hld=0, dec=0.4, sus=0, rel=0.3, syn=0),
    dict(dly=0, atk=0.8, hld=0, dec=1.0, sus=1.0, rel=1.0, syn=0),
    dict(dly=0, atk=0.01, hld=0, dec=0.1, sus=0.7, rel=0.2, syn=0),
]


def time_s(v):
    return 0.001 + 5 * min(1, max(0, v)) ** 3


def dh_s(v):
    return 2 * min(1, max(0, v)) ** 2


# ---------------------------------------------------------------------------
# La reference : l'ampli de CP Source, un echantillon apres l'autre.


def coefs(p, tempo, bar):
    spb = 60 / tempo if tempo > 1 else 0.5
    beats = [0, 0.125, 0.25, 0.5, 1, 2, bar, 2 * bar][int(round(p["syn"]))]
    u = beats * spb
    at, dc, rl, dl, hd = p["atk"], p["dec"], p["rel"], p["dly"], p["hld"]
    if u > 0:
        def tv(t):
            return 0 if t <= 0.001 else min(1, ((t - 0.001) / 5) ** (1 / 3))

        def dv(t):
            return 0 if t <= 0 else min(1, math.sqrt(t / 2))

        def stp(v, lo):
            return max(lo, int(math.floor(v * 16 + 0.5)))

        at = stp(tv(at), 1) * u
        dc = stp(tv(dc), 1) * u
        rl = stp(tv(rl), 1) * u
        dl = stp(dv(dl), 0) * u
        hd = stp(dv(hd), 0) * u
    at, dc, rl = max(at, 1e-4), max(dc, 1e-4), max(rl, 1e-4)
    return dict(
        atk=1 / (at * SR),
        dec=1 - math.exp(-4 / (dc * SR)),
        rel=1 - math.exp(-4 / (rl * SR)),
        dly=int(math.floor(max(0, dl) * SR + 0.5)),
        hld=int(math.floor(max(0, hd) * SR + 0.5)),
        sus=max(0, min(1, p["sus"])),
    )


class Env:
    def __init__(self):
        self.st = 0  # 0 repos, 1 retard, 2 attaque, 3 maintien, 4 chute, 5 relachement, 6 fondu
        self.lv = 0.0
        self.ct = 0
        self.fd = 0.0

    def strike(self, c):
        if c["dly"] > 0:
            self.st, self.ct = 1, c["dly"]
        else:
            self.st, self.ct = 2, 0

    def sample(self, c):
        st = self.st
        if st in (1, 3):
            # CP Source : `count <= 1` passe a l'etape suivante, sinon -1.
            if self.ct <= 1:
                self.st = 2 if st == 1 else 4
            else:
                self.ct -= 1
        elif st == 2:
            self.lv += c["atk"]
            # Le compte ideal (le JSFX le calcule d'un coup ; une somme pas a
            # pas peut prendre un echantillon de plus, au bruit pres).
            if self.lv >= 1 - 1e-9:
                self.lv = 1.0
                if c["hld"] > 0:
                    self.st, self.ct = 3, c["hld"]
                else:
                    self.st = 4
        elif st == 4:
            self.lv += (c["sus"] - self.lv) * c["dec"]
            if c["sus"] <= 0 and self.lv < 1e-5:
                self.st, self.lv = 0, 0.0
        elif st == 5:
            self.lv -= self.lv * c["rel"]
            if self.lv < 1e-5:
                self.st, self.lv = 0, 0.0
        elif st == 6:
            self.lv -= self.fd
            if self.lv <= 1e-12:
                self.st, self.lv = 0, 0.0


class Ref:
    """Les quatre enveloppes et ce qui est tenu (touches, pedale, clavier)."""

    def __init__(self, params, tempo=120, bar=4):
        self.p = [dict(x) for x in params]
        self.tempo, self.bar = tempo, bar
        self.env = [Env() for _ in range(4)]
        self.hk, self.sk = set(), set()
        self.pedal = False
        self.kbh = self.kbs = False
        self.kg_prev, self.kn_prev = False, -1
        self.c = None

    def held(self):
        return self.hk or self.sk or self.kbh or self.kbs

    def strike(self):
        for e, c in zip(self.env, self.c):
            e.strike(c)

    def release_if_free(self):
        if not self.held():
            for e in self.env:
                if 1 <= e.st <= 4:
                    e.st = 5

    def midi(self, b0, b1, b2):
        s = b0 & 0xF0
        if s == 0x90 and b2 > 0:
            self.hk.add(b1)
            self.sk.discard(b1)
            self.strike()
        elif s in (0x80, 0x90):
            if b1 in self.hk:
                self.hk.discard(b1)
                if self.pedal:
                    self.sk.add(b1)
                else:
                    self.release_if_free()
        elif s == 0xB0:
            if b1 == 64:
                self.set_pedal(b2 >= 64)
            elif b1 == 121:
                self.set_pedal(False)
            elif b1 in (120, 123):
                self.hk.clear()
                self.sk.clear()
                self.kbh = self.kbs = False
                if b1 == 120:
                    for e in self.env:
                        if e.st > 0 and e.lv > 0:
                            e.st, e.fd = 6, e.lv / (0.005 * SR)
                        else:
                            e.st, e.lv = 0, 0.0
                else:
                    self.release_if_free()

    def set_pedal(self, down):
        if down:
            self.pedal = True
        elif self.pedal:
            self.pedal = False
            self.sk.clear()
            self.kbs = False
            self.release_if_free()

    def block_start(self, kgate, knote):
        self.c = [coefs(p, self.tempo, self.bar) for p in self.p]
        kg, kn = kgate > 0.5, int(math.floor(knote + 0.5))
        if kg and (not self.kg_prev or kn != self.kn_prev):
            self.kbh, self.kbs = True, False
            self.strike()
        if not kg and self.kg_prev and self.kbh:
            self.kbh = False
            if self.pedal:
                self.kbs = True
            else:
                self.release_if_free()
        self.kg_prev, self.kn_prev = kg, kn

    def run_block(self, n, events):
        """events : (offset, b0, b1, b2), tries."""
        ev = list(events)
        for t in range(n):
            while ev and ev[0][0] <= t:
                _, b0, b1, b2 = ev.pop(0)
                self.midi(b0, b1, b2)
            for e, c in zip(self.env, self.c):
                e.sample(c)
        for _, b0, b1, b2 in ev:
            self.midi(b0, b1, b2)

    def levels(self):
        return [e.lv for e in self.env]


# ---------------------------------------------------------------------------
# eelrun


def eelrun(jsfx, lines):
    with tempfile.TemporaryDirectory() as d:
        sc = os.path.join(d, "scenario.txt")
        with open(sc, "w") as f:
            f.write("\n".join(lines) + "\n")
        r = subprocess.run([EELRUN, jsfx, sc], capture_output=True, text=True, cwd=d)
    if r.returncode != 0 or "ERREUR" in r.stdout:
        print(r.stdout, r.stderr)
        raise SystemExit("eelrun a echoue")
    return r.stdout


def prints(out):
    """Les « slider N = V », dans l'ordre."""
    vals = []
    for line in out.splitlines():
        if line.startswith("slider "):
            a, b = line[7:].split(" = ")
            vals.append((int(a), float(b)))
    return vals


def setup_lines(params, block, tempo=120, tsig=(4, 4)):
    lines = ["srate %d" % SR, "block %d" % block, "tempo %g" % tempo, "tsig %d %d" % tsig]
    for n, p in enumerate(params):
        for k, f in enumerate(FIELDS):
            lines.append("set %d %.9g" % (sl(n, k), p[f]))
    return lines


class Scenario:
    """Une suite de pas : evenements MIDI dates (depuis le debut du pas) et
    le clavier de la fenetre (tenu pendant tout le pas)."""

    def __init__(self, params, block, tempo=120, tsig=(4, 4)):
        self.params = params
        self.block = block
        self.tempo = tempo
        self.tsig = tsig
        self.steps = []

    def add(self, frames, events=(), kgate=0, knote=60):
        self.steps.append((frames, list(events), kgate, knote))

    def play(self):
        """Rend (jsfx, ref, sortie) : les quatre sorties a la fin de chaque pas."""
        lines = setup_lines(self.params, self.block, self.tempo, self.tsig)
        ref = Ref(self.params, self.tempo, self.tsig[0] * 4 / self.tsig[1])
        frame = 0
        ref_out = []
        for frames, events, kgate, knote in self.steps:
            assert frames % self.block == 0
            lines.append("set 11 %d" % knote)
            lines.append("set 12 %d" % kgate)
            for t, b0, b1, b2 in events:
                lines.append("raw %d %d %d %d" % (frame + t, b0, b1, b2))
            lines.append("run %d" % frames)
            lines.append("print " + " ".join(str(o) for o in OUT))
            for b in range(frames // self.block):
                ref.block_start(kgate, knote)
                lo = b * self.block
                evs = [(t - lo, b0, b1, b2) for t, b0, b1, b2 in events if lo <= t < lo + self.block]
                ref.run_block(self.block, evs)
            ref_out.append(ref.levels())
            frame += frames
        out = eelrun(NOTES, lines)
        got = [v for _, v in prints(out)]
        js = [got[i * 4:(i + 1) * 4] for i in range(len(self.steps))]
        return js, ref_out, out


def close(a, b, tol=2e-5):
    return all(abs(x - y) <= tol + 1e-4 * abs(y) for x, y in zip(a, b))


def on(t, k, v=100, ch=0):
    return (t, 0x90 | ch, k, v)


def off(t, k, ch=0):
    return (t, 0x80 | ch, k, 0)


def cc(t, c, v):
    return (t, 0xB0, c, v)


# ---------------------------------------------------------------------------
# Les essais


def test_defaults_follow_the_reference():
    for block in (64, 512):
        s = Scenario(DEFAULTS, block)
        s.add(block, [on(10, 60)])
        for _ in range(20):
            s.add(block)
        s.add(block, [off(5, 60)])
        for _ in range(40):
            s.add(block)
        js, ref, _ = s.play()
        bad = [i for i, (a, b) in enumerate(zip(js, ref)) if not close(a, b)]
        check(not bad, "defauts, blocs de %d : la reference a chaque bloc %s" % (
            block, "" if not bad else "(ecart au pas %d : %s / %s)" % (bad[0], js[bad[0]], ref[bad[0]])))


def test_known_lengths():
    # Une attaque de 0,1 s : 0,1 a 10 ms, 0,5 a 50 ms.
    p = [dict(d) for d in DEFAULTS]
    p[1] = dict(dly=0, atk=0.1, hld=0, dec=0.2, sus=0.5, rel=0.1, syn=0)
    s = Scenario(p, 480)
    s.add(480, [on(0, 60)])     # 10 ms
    for _ in range(4):
        s.add(480)              # 50 ms
    js, _, _ = s.play()
    check(abs(js[0][1] - 0.1) < 1e-3, "attaque 0,1 s : 0,1 a 10 ms (%.4f)" % js[0][1])
    check(abs(js[4][1] - 0.5) < 1e-3, "attaque 0,1 s : 0,5 a 50 ms (%.4f)" % js[4][1])
    # Le retard de 50 ms puis l'attaque (1 a 150 ms), le maintien de 0,1 s a
    # 1 (jusqu'a 250 ms), puis la chute.
    p[1] = dict(dly=0.05, atk=0.1, hld=0.1, dec=0.2, sus=0.5, rel=0.1, syn=0)
    s = Scenario(p, 480)
    s.add(480 * 5, [on(0, 60)])   # 50 ms : encore 0
    s.add(480 * 5)                # 100 ms : 0,5
    s.add(480 * 10)               # 200 ms : maintenu a 1
    s.add(480 * 10)               # 300 ms : 50 ms de chute
    js, _, _ = s.play()
    check(js[0][1] == 0.0, "retard 50 ms : rien avant (%.4f)" % js[0][1])
    check(abs(js[1][1] - 0.5) < 1e-3, "retard puis attaque : 0,5 a 100 ms (%.4f)" % js[1][1])
    check(js[2][1] == 1.0, "maintien de 0,1 s : 1 a 200 ms (%.4f)" % js[2][1])
    expect = 0.5 + 0.5 * math.exp(-4 * 0.05 / 0.2)
    check(abs(js[3][1] - expect) < 1e-3, "chute t/4 : %.4f a 300 ms (%.4f)" % (expect, js[3][1]))
    # Le relachement t/4 : e^-4 au bout de R.
    p[1] = dict(dly=0, atk=0.001, hld=0, dec=0.01, sus=1.0, rel=0.2, syn=0)
    s = Scenario(p, 480)
    s.add(480 * 10, [on(0, 60)])
    s.add(480 * 20, [off(0, 60)])
    js, _, _ = s.play()
    check(abs(js[1][1] - math.exp(-4)) < 1e-3, "relachement 0,2 s : e^-4 au bout (%.4f)" % js[1][1])


def test_sync_at_120():
    # 1/16 (case 2) a 120 BPM : 0,125 s ; attaque de v = 4/16 : 4 pas = 0,5 s.
    p = [dict(d) for d in DEFAULTS]
    p[1] = dict(dly=0, atk=time_s(4 / 16), hld=0, dec=0.3, sus=1.0, rel=0.3, syn=2)
    s = Scenario(p, 480, tempo=120)
    s.add(480 * 25, [on(0, 60)])   # 0,25 s
    s.add(480 * 25)                # 0,5 s
    js, ref, _ = s.play()
    check(abs(js[0][1] - 0.5) < 1e-3, "1/16 x 4 a 120 BPM : 0,5 a 0,25 s (%.4f)" % js[0][1])
    check(abs(js[1][1] - 1.0) < 1e-3, "1/16 x 4 a 120 BPM : 1 a 0,5 s (%.4f)" % js[1][1])
    check(all(close(a, b) for a, b in zip(js, ref)), "synchro : la reference")
    # ENV 1 copiee de l'ampli de CP Source : Attack v = 0,3, Amp Sync 1/8 (3)
    # : CP Source fait round(16 x 0,3) = 5 pas de 1/8 = 1,25 s.
    p[0] = dict(dly=0, atk=time_s(0.3), hld=0, dec=0.3, sus=1.0, rel=0.3, syn=3)
    s = Scenario(p, 240, tempo=120)
    s.add(240 * 125, [on(0, 60)])  # 0,625 s
    js, _, _ = s.play()
    check(abs(js[0][0] - 0.5) < 1e-3, "ENV 1 = ampli (v 0,3, 1/8) : 5 x 1/8, 0,5 a 0,625 s (%.4f)" % js[0][0])
    # Le retard cale : dh(v = 2/16) donne 2 pas de 1/4 = 1 s ; 1 bar en 3/4 =
    # 3 noires = 1,5 s d'attaque (v = 1/16).
    p[2] = dict(dly=dh_s(2 / 16), atk=time_s(1 / 16), hld=0, dec=0.3, sus=1.0, rel=0.3, syn=4)
    p[3] = dict(dly=0, atk=time_s(1 / 16), hld=0, dec=0.3, sus=1.0, rel=0.3, syn=6)
    s = Scenario(p, 480, tempo=120, tsig=(3, 4))
    s.add(480 * 100, [on(0, 60)])   # 1 s : la fin du retard
    s.add(480 * 25)                 # 1,25 s
    js, _, _ = s.play()
    check(js[0][2] == 0.0 and abs(js[1][2] - 0.5) < 1e-3,
          "retard cale 2 x 1/4 puis 1/4 : 0 a 1 s, 0,5 a 1,25 s (%.4f, %.4f)" % (js[0][2], js[1][2]))
    check(abs(js[1][3] - 1.25 / 1.5) < 1e-3, "1 bar en 3/4 : 1,5 s (%.4f a 1,25 s)" % js[1][3])


def test_retrigger_release_pedal():
    p = [dict(d) for d in DEFAULTS]
    p[1] = dict(dly=0, atk=0.1, hld=0, dec=0.2, sus=0.5, rel=0.2, syn=0)
    s = Scenario(p, 480)
    s.add(480 * 20, [on(0, 60)])                 # 200 ms : vers 0,5
    s.add(480 * 5, [on(0, 64)])                  # refrappe depuis le niveau courant
    s.add(480 * 5, [off(0, 60)])                 # 64 tient encore
    s.add(480 * 5, [cc(0, 64, 127), off(0, 64)])  # la pedale tient
    s.add(480 * 5, [cc(0, 64, 0)])               # pedale levee : relachement
    js, ref, _ = s.play()
    check(all(close(a, b) for a, b in zip(js, ref)), "refrappe, pedale : la reference")
    lv0 = js[0][1]
    # Depuis zero, 50 ms d'attaque de 0,1 s donneraient 0,5.
    check(js[1][1] > lv0 + 0.3, "refrappe depuis le niveau courant %.3f : %.3f apres 50 ms" % (lv0, js[1][1]))
    check(js[2][1] > 0.5, "une touche encore tenue : pas de relachement (%.3f)" % js[2][1])
    check(js[3][1] > 0.5, "pedale : la touche levee tient (%.3f)" % js[3][1])
    check(js[4][1] < js[3][1] * math.exp(-1) + 0.01, "pedale levee : le relachement (%.3f)" % js[4][1])


def test_cc120_cc123():
    p = [dict(d) for d in DEFAULTS]
    s = Scenario(p, 48)
    s.add(48 * 100, [on(0, 60), on(0, 67)])   # 100 ms
    s.add(48 * 2, [cc(0, 120, 0)])            # 2 ms dans le fondu
    s.add(48 * 4)                             # 6 ms : eteint
    s.add(48 * 100, [on(0, 62)])
    s.add(48 * 10, [cc(0, 123, 0)])
    js, ref, _ = s.play()
    check(all(close(a, b) for a, b in zip(js, ref)), "CC 120 / 123 : la reference")
    check(0 < js[1][2] < 0.7 and js[2] == [0.0, 0.0, 0.0, 0.0], "CC 120 : tout se tait en 5 ms (%s)" % js[2])
    check(js[4][3] < js[3][3], "CC 123 : relachement (%.3f < %.3f)" % (js[4][3], js[3][3]))


def test_window_keyboard_counts():
    p = [dict(d) for d in DEFAULTS]
    p[1] = dict(dly=0, atk=0.01, hld=0, dec=0.05, sus=0.6, rel=0.1, syn=0)
    s = Scenario(p, 256)
    s.add(256 * 40, kgate=1, knote=60)                   # la porte : frappe
    s.add(256 * 4, [on(0, 72)], kgate=1, knote=60)       # une note MIDI en plus
    s.add(256 * 4, [off(0, 72)], kgate=1, knote=60)      # la porte tient encore
    s.add(256 * 4, kgate=1, knote=62)                    # glissando : refrappe
    s.add(256 * 40, kgate=0, knote=62)                   # porte levee : relachement
    js, ref, _ = s.play()
    check(all(close(a, b) for a, b in zip(js, ref)), "clavier de la fenetre : la reference")
    check(abs(js[0][1] - 0.6) < 1e-3 and abs(js[2][1] - 0.6) < 0.05, "la porte tient comme une touche")
    check(js[4][1] < 0.01, "porte levee : relachee (%.4f)" % js[4][1])


def test_random_against_reference():
    rng = random.Random(7)
    worst = 0.0
    for _ in range(12):
        block = rng.choice([32, 64, 128, 256, 441, 512, 1024])
        params = []
        for _n in range(4):
            params.append(dict(
                dly=rng.choice([0, 0, rng.uniform(0, 0.05)]),
                atk=rng.choice([0.001, rng.uniform(0.001, 0.2)]),
                hld=rng.choice([0, 0, rng.uniform(0, 0.05)]),
                dec=rng.uniform(0.001, 0.3),
                sus=rng.choice([0, 1, rng.random()]),
                rel=rng.uniform(0.001, 0.3),
                syn=rng.choice([0, 0, 0, 1, 2, 3]),
            ))
        tempo = rng.choice([90, 120, 173.5])
        s = Scenario(params, block, tempo=tempo)
        kg = 0
        for _s in range(60):
            evs = []
            for _e in range(rng.choice([0, 0, 1, 2, 3])):
                t = rng.randrange(block)
                r = rng.random()
                k = rng.choice([60, 62, 64, 67])
                if r < 0.4:
                    evs.append(on(t, k, rng.randrange(1, 128)))
                elif r < 0.8:
                    evs.append(off(t, k))
                elif r < 0.9:
                    evs.append(cc(t, 64, rng.choice([0, 127])))
                elif r < 0.95:
                    evs.append(cc(t, 123, 0))
                else:
                    evs.append(cc(t, 120, 0))
            evs.sort(key=lambda e: e[0])
            if rng.random() < 0.1:
                kg = 1 - kg
            s.add(block, evs, kgate=kg, knote=rng.choice([60, 60, 61]))
        js, ref, _ = s.play()
        for a, b in zip(js, ref):
            worst = max(worst, max(abs(x - y) for x, y in zip(a, b)))
    check(worst < 1e-4, "12 scenarios tires au hasard : ecart maximal %.2e" % worst)


def test_midi_passes_and_notes_still_work():
    lines = setup_lines(DEFAULTS, 512) + [
        "set 5 48", "set 6 72",
        "raw 100 144 60 127", "raw 200 176 1 64", "raw 300 224 0 64", "raw 400 128 60 0",
        "run 1024", "print 1 2 4",
    ]
    out = eelrun(NOTES, lines)
    v = dict(prints(out))
    check("renvoyes 4" in out, "le MIDI de la piste ressort (4 messages)")
    check(abs(v[1] - 0.5) < 1e-6 and abs(v[2] - 1.0) < 1e-6,
          "NOTE et VEL marchent toujours (%.3f, %.3f)" % (v[1], v[2]))


def test_keys():
    lines = [
        "srate 48000", "block 512",
        "run 512", "sent",
        "set 1 64", "set 3 90", "set 2 1", "raw 700 144 40 80", "run 1024", "sent",
        "set 1 67", "run 512", "sent",
        "set 2 0", "run 512", "sent",
        "set 4 3", "set 1 70", "set 2 1", "run 512", "set 4 5", "set 2 0", "run 512", "sent",
        "set 2 1", "set 2 0", "run 512", "sent",
    ]
    out = eelrun(KEYS, lines)
    sent = [tuple(int(x) for x in line.split()[1:]) for line in out.splitlines() if line.startswith("sent ")]
    check(sent[0] == (512, 0x90, 64, 90), "arete montante : note 64 vel 90 a l'echantillon 0 (%s)" % (sent[0],))
    check(sent[1] == (700, 0x90, 40, 80), "le MIDI de la piste passe tel quel (%s)" % (sent[1],))
    check(sent[2:4] == [(1536, 0x80, 64, 0), (1536, 0x90, 67, 90)],
          "glissando : fin de 64 puis 67 (%s)" % (sent[2:4],))
    check(sent[4] == (2048, 0x80, 67, 0), "arete descendante : fin de 67 (%s)" % (sent[4],))
    check(sent[5:7] == [(2560, 0x92, 70, 90), (3072, 0x82, 70, 0)],
          "canal 3 ; la fin garde le canal de la note (%s)" % (sent[5:7],))
    check(len(sent) == 7, "un clic dans un seul bloc ne joue rien (%d messages)" % len(sent))


def main():
    if not os.path.exists(EELRUN):
        raise SystemExit("eelrun introuvable : %s (tools/eel_real/build.cmd)" % EELRUN)
    test_defaults_follow_the_reference()
    test_known_lengths()
    test_sync_at_120()
    test_retrigger_release_pedal()
    test_cc120_cc123()
    test_window_keyboard_counts()
    test_random_against_reference()
    test_midi_passes_and_notes_still_work()
    test_keys()
    print("echecs : %d" % fails)
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
