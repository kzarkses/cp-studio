// eelrun -- un JSFX JOUE par le vrai EEL2 (WDL de Cockos), sur un SCENARIO.
//
// POURQUOI CE FICHIER EXISTE (2026-11-29)
// eelcheck juge qu'un JSFX compile et le fait tourner sur un signal fixe, sans
// MIDI. Un instrument (le CP Sampler) ne se juge qu'en lui jouant des notes,
// en reglant ses parametres et en lui faisant lire des fichiers : ce
// programme le fait, a l'echantillon pres, avec le compilateur que REAPER
// embarque. Les chaines et les fichiers sont ceux de eelhost.h (fichiers
// .wav, et fichiers texte relus comme REAPER : relatif = dossier de l'effet,
// puis Data/).
//
// usage : eelrun <fichier.jsfx> <scenario.txt>
// Le scenario, une commande par ligne (# commente) :
//   srate N          la frequence (48000 ; avant le premier run)
//   block N          la taille des blocs (512)
//   data DIR         le dossier Data/ (avec son separateur final)
//   set N V          le curseur N prend la valeur V (avant le bloc suivant)
//   note T P V       une note (canal 1) au frame T (absolu)
//   off T P          sa fin
//   cc T C V         un controleur
//   raw T A B C      un message de trois octets quelconque (decimal)
//   tempo BPM        la variable `tempo` (120)
//   tsig N D         `ts_num` / `ts_denom` (4/4)
//   play S           `play_state` (1 au depart ; 0 a l'arret)
//   beat B           `beat_position` vaut B a ce frame, puis avance au tempo :
//                    au debut de chaque bloc, B + (frame - frame du `beat`)
//                    x tempo / (60 x srate) ; `tempo` repart du point atteint
//   trace N...       apres chaque bloc, une ligne « trace FRAME v... » des
//                    curseurs demandes (%.17g) ; `trace` seul l'arrete
//   save FICHIER     @serialize en ecriture, le flux (doubles) dans FICHIER
//   load FICHIER     @serialize en lecture depuis FICHIER (apres @init, comme
//                    REAPER a l'ouverture d'un projet)
//   sent             ecrit le MIDI renvoye depuis le dernier `sent`, une
//                    ligne « sent T A B C » par message (T absolu), puis
//                    l'oublie
//   run N            joue N frames
//   input FICHIER C  l'entree audio : des doubles entrelaces sur C canaux,
//                    rejoues en boucle (la trame F lit la trame F modulo sa
//                    longueur) ; `input -` la rend au silence. Repond
//                    « input N » (ses trames) : un banc qui ne le lit pas
//                    parle a un eelrun d'avant
//   init             rejoue @init et @slider (ce que REAPER fait au depart du
//                    transport d'un effet sans `ext_noinit`)
//   print N...       ecrit les curseurs demandes
//   dump FICHIER C   ecrit dans FICHIER les canaux 0..C-1 joues depuis le
//                    debut (doubles entrelaces), a la fin
//   gmem I V...      la memoire partagee (gmem) recoit V... des la case I
//                    (ce qu'une extension ecrit par gmem_write)
//   gprint I...      ecrit « gmem I = V » (%.17g) par case demandee
//   mem I...         ecrit « mem I = V » (%.17g) par case de la memoire de
//                    l'effet demandee (pour comprendre un ecart)
//   opens            ecrit « opens init A slider B block C sample D
//                    serialize E » : les `file_open` de chaque section
//                    depuis le debut
// La sortie : une ligne « slider N = V » par curseur demande, puis « ok ».
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include <vector>
#include "ns-eel.h"
#include "eelhost.h"

extern "C" {
void NSEEL_HOSTSTUB_EnterMutex(void) {}
void NSEEL_HOSTSTUB_LeaveMutex(void) {}
// La case de gmem (nseel-ram.c ; declaree par ns-eel-int.h seulement).
EEL_F * NSEEL_CGEN_CALL __NSEEL_RAMAllocGMEM(EEL_F ***blocks, unsigned int w);
}

// Une section, comptee (les fichiers qu'elle ouvre).
static void run_sec(NSEEL_CODEHANDLE *h, int k) {
  if (!h[k]) return;
  host_section = k;
  NSEEL_code_execute(h[k]);
  host_section = -1;
}

static char *readall(const char *p) {
  FILE *f = fopen(p, "rb");
  if (!f) return NULL;
  fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
  char *b = (char *)malloc(n + 1);
  if (fread(b, 1, n, f) != (size_t)n) { fclose(f); free(b); return NULL; }
  b[n] = 0; fclose(f); return b;
}

static const char *secnames[] = { "init", "slider", "block", "sample", "gfx", "serialize" };
static char *sec[6]; static int secline[6]; static size_t seccap[6], seclen[6];

typedef struct { char name[64]; double def; int index; } Sl;
static Sl sl[256]; static int nsl = 0;
static EEL_F *slv[257];
static EEL_F *splv[64];

static void secadd(int i, const char *s, size_t n) {
  if (!sec[i]) { seccap[i] = 1 << 16; sec[i] = (char *)malloc(seccap[i]); sec[i][0] = 0; seclen[i] = 0; }
  if (seclen[i] + n + 2 >= seccap[i]) {
    seccap[i] = (seccap[i] + n + 2) * 2;
    sec[i] = (char *)realloc(sec[i], seccap[i]);
  }
  memcpy(sec[i] + seclen[i], s, n); seclen[i] += n;
  sec[i][seclen[i]++] = '\n'; sec[i][seclen[i]] = 0;
}

static void parse(char *src) {
  int line = 1, cur = -1;
  char *p = src;
  while (*p) {
    char *e = strchr(p, '\n');
    size_t L = e ? (size_t)(e - p) : strlen(p);
    if (L && p[L - 1] == '\r') L--;
    int handled = 0;
    if (p[0] == '@') {
      for (int i = 0; i < 6; i++) {
        size_t n = strlen(secnames[i]);
        if (L >= n + 1 && !strncmp(p + 1, secnames[i], n) &&
            (L == n + 1 || p[1 + n] == ' ' || p[1 + n] == '\t')) {
          cur = i; secline[i] = line; handled = 1;
          if (i == 4) secadd(i, "", 0);
          else secadd(i, p + 1 + n, L - 1 - n);
          break;
        }
      }
    }
    if (!handled) {
      if (cur < 0) {
        char buf[1024]; size_t c = L < 1023 ? L : 1023; memcpy(buf, p, c); buf[c] = 0;
        int n; char *colon;
        if (sscanf(buf, "slider%d:", &n) == 1 && n >= 1 && n <= 256 && (colon = strchr(buf, ':'))) {
          char *s = colon + 1; char name[64] = {0}; double def = 0;
          char *eq = strchr(s, '='); char *lt = strchr(s, '<');
          if (eq && (!lt || eq < lt)) {
            size_t k = (size_t)(eq - s); if (k > 63) k = 63;
            memcpy(name, s, k); name[k] = 0; def = atof(eq + 1);
          } else { sprintf(name, "slider%d", n); def = atof(s); }
          if (nsl < 256) { strcpy(sl[nsl].name, name); sl[nsl].def = def; sl[nsl].index = n; nsl++; }
        }
      } else if (cur < 6) {
        secadd(cur, p, L);
      }
    }
    line++;
    if (!e) break;
    p = e + 1;
  }
}

// --- le MIDI : une file d'evenements dates -----------------------------------
struct Ev { long t; unsigned char b[3]; int len; };
static std::vector<Ev> evq;      // a livrer (triee a l'insertion)
static std::vector<Ev> blockq;   // ceux du bloc courant
static size_t blockq_pos = 0;
static long block_start = 0, block_len = 512;
static std::vector<Ev> sent;     // ce que l'effet renvoie
static size_t sent_pos = 0;      // le premier message pas encore ecrit

static void evq_add(long t, int a, int b, int c, int len) {
  Ev e; e.t = t; e.b[0] = (unsigned char)a; e.b[1] = (unsigned char)b; e.b[2] = (unsigned char)c; e.len = len;
  size_t i = evq.size();
  evq.push_back(e);
  while (i > 0 && evq[i - 1].t > e.t) { evq[i] = evq[i - 1]; i--; }
  evq[i] = e;
}

static HostCtx host;

// midirecv_buf(offset, buf, maxlen) : rend la longueur, pose le decalage.
static EEL_F NSEEL_CGEN_CALL f_midirecv_buf(void *o, INT_PTR np, EEL_F **a) {
  (void)o; (void)np;
  if (blockq_pos >= blockq.size()) return 0;
  const Ev &e = blockq[blockq_pos++];
  *a[0] = (EEL_F)(e.t - block_start);
  unsigned int offs = (unsigned int)(*a[1] + 0.00001);
  int valid = 0;
  EEL_F *p = NSEEL_VM_getramptr(host.vm, offs, &valid);
  if (!p || valid < e.len) return 0;
  for (int k = 0; k < e.len; k++) p[k] = e.b[k];
  return (EEL_F)e.len;
}

// midisend_buf(offset, buf, len) : les trois premiers octets sont gardes,
// `sent` les ecrit (un message plus long : « buf »).
static EEL_F NSEEL_CGEN_CALL f_midisend_buf(void *o, INT_PTR np, EEL_F **a) {
  (void)o; (void)np;
  Ev e; e.t = block_start + (long)*a[0]; e.len = (int)*a[2];
  if (e.len < 1 || e.len > 3) e.len = 0;
  unsigned int offs = (unsigned int)(*a[1] + 0.00001);
  int valid = 0;
  EEL_F *p = NSEEL_VM_getramptr(host.vm, offs, &valid);
  for (int k = 0; k < 3; k++) e.b[k] = (p && k < e.len && k < valid) ? (unsigned char)p[k] : 0;
  sent.push_back(e);
  return *a[2];
}

static EEL_F NSEEL_CGEN_CALL f_zero(void *o, INT_PTR np, EEL_F **a) { (void)o; (void)np; (void)a; return 0; }

// midirecv(offset, msg1, msg2, msg3) ou midirecv(offset, msg1, msg23) : rend
// 1 et pose le message, 0 quand le bloc n'en a plus (comme REAPER, les
// messages longs ne passent pas par ici).
static EEL_F NSEEL_CGEN_CALL f_midirecv(void *o, INT_PTR np, EEL_F **a) {
  (void)o;
  while (blockq_pos < blockq.size() && blockq[blockq_pos].len != 3) blockq_pos++;
  if (blockq_pos >= blockq.size()) return 0;
  const Ev &e = blockq[blockq_pos++];
  *a[0] = (EEL_F)(e.t - block_start);
  *a[1] = e.b[0];
  if (np >= 4) { *a[2] = e.b[1]; *a[3] = e.b[2]; }
  else *a[2] = (EEL_F)(e.b[1] + 256 * e.b[2]);
  return 1;
}

// midisend(offset, msg1, msg2, msg3) ou midisend(offset, msg1, msg23).
static EEL_F NSEEL_CGEN_CALL f_midisend(void *o, INT_PTR np, EEL_F **a) {
  (void)o;
  Ev e; e.t = block_start + (long)*a[0]; e.len = 3;
  int m1 = (int)*a[1], m2, m3;
  if (np >= 4) { m2 = (int)*a[2]; m3 = (int)*a[3]; }
  else { int m23 = (int)*a[2]; m2 = m23 & 0xFF; m3 = (m23 >> 8) & 0xFF; }
  e.b[0] = (unsigned char)m1; e.b[1] = (unsigned char)m2; e.b[2] = (unsigned char)m3;
  sent.push_back(e);
  return 1;
}
// slider(n) et spl(n) rendent une REFERENCE, comme dans REAPER :
// « spl(ch) += valeur » ecrit le canal (2026-11-29 : rendus par valeur, ces
// ecritures se perdaient et un instrument restait muet dans le harnais).
static EEL_F slider_dummy, spl_dummy;
static EEL_F * NSEEL_CGEN_CALL f_slider(void *o, EEL_F *a) {
  (void)o; int i = (int)(*a + 0.5);
  return (i >= 1 && i <= 256 && slv[i]) ? slv[i] : &slider_dummy;
}
static EEL_F * NSEEL_CGEN_CALL f_spl(void *o, EEL_F *a) {
  (void)o; int i = (int)(*a + 0.5);
  return (i >= 0 && i < 64 && splv[i]) ? splv[i] : &spl_dummy;
}

static void gfx_register(void) {
  static const struct { const char *name; int np; int exact; } G[] = {
    { "gfx_lineto", 2, 0 }, { "gfx_rectto", 2, 1 }, { "gfx_rect", 4, 0 }, { "gfx_line", 4, 0 },
    { "gfx_gradrect", 8, 0 }, { "gfx_muladdrect", 7, 0 }, { "gfx_deltablit", 9, 0 },
    { "gfx_transformblit", 8, 1 }, { "gfx_circle", 3, 0 }, { "gfx_triangle", 6, 0 },
    { "gfx_roundrect", 5, 0 }, { "gfx_arc", 5, 0 }, { "gfx_blurto", 2, 1 }, { "gfx_showmenu", 1, 1 },
    { "gfx_setcursor", 1, 0 }, { "gfx_drawnumber", 2, 1 }, { "gfx_drawchar", 1, 1 },
    { "gfx_drawstr", 1, 0 }, { "gfx_measurestr", 3, 1 }, { "gfx_measurechar", 3, 1 },
    { "gfx_printf", 1, 0 }, { "gfx_setpixel", 3, 1 }, { "gfx_getpixel", 3, 1 },
    { "gfx_getimgdim", 3, 1 }, { "gfx_setimgdim", 3, 1 }, { "gfx_loadimg", 2, 1 },
    { "gfx_blitext", 3, 1 }, { "gfx_blit", 1, 0 }, { "gfx_setfont", 1, 0 }, { "gfx_getfont", 1, 0 },
    { "gfx_set", 1, 0 }, { "gfx_getdropfile", 1, 0 }, { "gfx_getsyscol", 0, 0 }, { "gfx_getchar", 1, 0 },
  };
  for (size_t i = 0; i < sizeof(G) / sizeof(G[0]); i++)
    NSEEL_addfunc_varparm_ex(G[i].name, G[i].np, G[i].exact, NSEEL_PProc_THIS,
                             &f_zero, NSEEL_ADDFUNC_DESTINATION);
}

static void dirof(const char *path, char *out, size_t cap) {
  const char *s1 = strrchr(path, '/'), *s2 = strrchr(path, 92);
  const char *s = s1 > s2 ? s1 : s2;
  size_t n = s ? (size_t)(s - path + 1) : 0;
  if (n >= cap) n = cap - 1;
  memcpy(out, path, n); out[n] = 0;
}

int main(int argc, char **argv) {
  if (argc < 3) { printf("usage: eelrun file.jsfx scenario.txt\n"); return 2; }
  char *src = readall(argv[1]);
  if (!src) { printf("ERREUR lecture impossible : %s\n", argv[1]); return 2; }
  char *scen = readall(argv[2]);
  if (!scen) { printf("ERREUR scenario illisible : %s\n", argv[2]); return 2; }
  parse(src);
  dirof(argv[1], host_fxdir, sizeof(host_fxdir));

  NSEEL_init();
  host_register();
  gfx_register();
  NSEEL_addfunc_varparm("midirecv_buf", 3, NSEEL_PProc_THIS, &f_midirecv_buf);
  NSEEL_addfunc_varparm("midisend_buf", 3, NSEEL_PProc_THIS, &f_midisend_buf);
  NSEEL_addfunc_varparm("midirecv", 3, NSEEL_PProc_THIS, &f_midirecv);
  NSEEL_addfunc_varparm("midisend", 3, NSEEL_PProc_THIS, &f_midisend);
  NSEEL_addfunc_retptr("slider", 1, NSEEL_PProc_THIS, &f_slider);
  NSEEL_addfunc_retptr("spl", 1, NSEEL_PProc_THIS, &f_spl);
  NSEEL_addfunc_varparm("slider_automate", 1, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("sliderchange", 1, NSEEL_PProc_THIS, &f_zero);

  NSEEL_VMCTX vm = NSEEL_VM_alloc();
  NSEEL_VM_SetCustomFuncThis(vm, &host);
  NSEEL_VM_setramsize(vm, 33554432);
  host_vm(&host, vm);
  void *gram = NULL;
  NSEEL_VM_SetGRAM(vm, &gram);

  EEL_F *v_srate = NSEEL_VM_regvar(vm, "srate");
  EEL_F *v_sb = NSEEL_VM_regvar(vm, "samplesblock");
  EEL_F *v_tempo = NSEEL_VM_regvar(vm, "tempo");
  EEL_F *v_ps = NSEEL_VM_regvar(vm, "play_state");
  EEL_F *v_tsn = NSEEL_VM_regvar(vm, "ts_num");
  EEL_F *v_tsd = NSEEL_VM_regvar(vm, "ts_denom");
  EEL_F *v_beat = NSEEL_VM_regvar(vm, "beat_position");
  double beat_base = 0; long beat_frame = 0;
  std::vector<int> trace;
  for (int c = 0; c < 64; c++) { char nm[16]; sprintf(nm, "spl%d", c); splv[c] = NSEEL_VM_regvar(vm, nm); }
  for (int i = 0; i < nsl; i++) {
    EEL_F *v = NSEEL_VM_regvar(vm, sl[i].name);
    *v = sl[i].def; slv[sl[i].index] = v;
  }
  for (int i = 1; i <= 256; i++) {
    if (!slv[i]) { char nm[16]; sprintf(nm, "slider%d", i); slv[i] = NSEEL_VM_regvar(vm, nm); }
  }
  double srate = 48000;
  *v_srate = srate; *v_sb = 512; *v_tempo = 120; *v_ps = 1;
  *v_tsn = 4; *v_tsd = 4;

  NSEEL_CODEHANDLE h[6] = {0}; int bad = 0;
  for (int i = 0; i < 6; i++) {
    if (!sec[i]) continue;
    h[i] = NSEEL_code_compile_ex(vm, sec[i], secline[i], NSEEL_CODE_COMPILE_FLAG_COMMONFUNCS);
    if (!h[i]) {
      char *er = NSEEL_code_getcodeerror(vm);
      printf("ERREUR @%s : %s\n", secnames[i], er ? er : "?");
      bad = 1;
    }
  }
  if (bad) return 1;
  host_after_compile(&host, vm);

  int inited = 0;
  long frame = 0;
  int nch_dump = 0; char dump_path[1024] = "";
  std::vector<double> out;   // `stride` canaux par frame
  int stride = 0;            // 16, ou ceux de `dump` s'il est deja demande
  std::vector<double> in;    // l'entree audio, rejouee en boucle
  long in_ch = 0, in_frames = 0;
  char *line = scen;
  while (line && *line) {
    char *e = strchr(line, '\n');
    if (e) *e = 0;
    char cmd[32] = ""; long a = 0, b = 0, c = 0; double v = 0; char arg[1024] = "";
    if (line[0] != '#' && sscanf(line, "%31s", cmd) == 1) {
      if (!strcmp(cmd, "srate")) { sscanf(line, "%*s %lf", &srate); *v_srate = srate; }
      else if (!strcmp(cmd, "block")) { sscanf(line, "%*s %ld", &block_len); }
      else if (!strcmp(cmd, "data")) { sscanf(line, "%*s %1023[^\r]", host_datadir); }
      else if (!strcmp(cmd, "set")) {
        sscanf(line, "%*s %ld %lf", &a, &v);
        if (a >= 1 && a <= 256) *slv[a] = v;
        if (inited) run_sec(h, 1);
      }
      else if (!strcmp(cmd, "note")) { sscanf(line, "%*s %ld %ld %ld", &a, &b, &c); evq_add(a, 0x90, (int)b, (int)c, 3); }
      else if (!strcmp(cmd, "off")) { sscanf(line, "%*s %ld %ld", &a, &b); evq_add(a, 0x80, (int)b, 0, 3); }
      else if (!strcmp(cmd, "cc")) { sscanf(line, "%*s %ld %ld %ld", &a, &b, &c); evq_add(a, 0xB0, (int)b, (int)c, 3); }
      else if (!strcmp(cmd, "raw")) {
        long d = 0;
        sscanf(line, "%*s %ld %ld %ld %ld", &a, &b, &c, &d);
        evq_add(a, (int)b, (int)c, (int)d, 3);
      }
      else if (!strcmp(cmd, "tempo")) {
        sscanf(line, "%*s %lf", &v);
        beat_base = beat_base + (double)(frame - beat_frame) * *v_tempo / (60.0 * srate);
        beat_frame = frame;
        *v_tempo = v;
      }
      else if (!strcmp(cmd, "play")) { sscanf(line, "%*s %lf", &v); *v_ps = v; }
      else if (!strcmp(cmd, "beat")) { sscanf(line, "%*s %lf", &v); beat_base = v; beat_frame = frame; }
      else if (!strcmp(cmd, "trace")) {
        trace.clear();
        char *q = line + strlen(cmd);
        int n;
        while (sscanf(q, "%d", &n) == 1) {
          if (n >= 1 && n <= 256) trace.push_back(n);
          while (*q == ' ') q++;
          while (*q && *q != ' ') q++;
        }
      }
      else if (!strcmp(cmd, "save") || !strcmp(cmd, "load")) {
        char path[1024] = "";
        sscanf(line, "%*s %1023[^\r\n]", path);
        if (!inited) {
          run_sec(h, 0);
          run_sec(h, 1);
          inited = 1;
        }
        host_ser.n = 0; host_ser.pos = 0;
        if (!strcmp(cmd, "save")) {
          host_ser.mode = 1;
          run_sec(h, 5);
          FILE *sf = fopen(path, "wb");
          if (sf) { fwrite(host_ser.buf, sizeof(double), (size_t)host_ser.n, sf); fclose(sf); }
          else printf("ERREUR save %s\n", path);
        } else {
          FILE *sf = fopen(path, "rb");
          if (!sf) printf("ERREUR load %s\n", path);
          else {
            double d;
            while (fread(&d, sizeof(double), 1, sf) == 1) host_ser_push(d);
            fclose(sf);
          }
          host_ser.mode = 2;
          run_sec(h, 5);
        }
        host_ser.mode = 0;
      }
      else if (!strcmp(cmd, "tsig")) { sscanf(line, "%*s %ld %ld", &a, &b); *v_tsn = (EEL_F)a; *v_tsd = (EEL_F)b; }
      else if (!strcmp(cmd, "sent")) {
        for (; sent_pos < sent.size(); sent_pos++) {
          const Ev &e = sent[sent_pos];
          if (e.len == 3) printf("sent %ld %d %d %d\n", e.t, e.b[0], e.b[1], e.b[2]);
          else printf("sent %ld buf\n", e.t);
        }
      }
      else if (!strcmp(cmd, "init")) {
        if (inited) { run_sec(h, 0); run_sec(h, 1); }
      }
      else if (!strcmp(cmd, "input")) {
        sscanf(line, "%*s %1023s %ld", arg, &a);
        in.clear(); in_frames = 0; in_ch = a < 1 ? 1 : a > 16 ? 16 : a;
        if (strcmp(arg, "-")) {
          FILE *af = fopen(arg, "rb");
          if (!af) printf("ERREUR input %s\n", arg);
          else {
            double buf[4096]; size_t got;
            while ((got = fread(buf, sizeof(double), 4096, af)) > 0) in.insert(in.end(), buf, buf + got);
            fclose(af);
            in_frames = (long)(in.size() / (size_t)in_ch);
          }
        }
        printf("input %ld\n", in_frames);
      }
      else if (!strcmp(cmd, "dump")) { sscanf(line, "%*s %1023s %d", dump_path, &nch_dump); }
      else if (!strcmp(cmd, "gmem") || !strcmp(cmd, "gprint")) {
        int put = !strcmp(cmd, "gmem");
        char *q = line + strlen(cmd);
        long idx = -1;
        double x;
        int n;
        if (put && sscanf(q, "%ld%n", &idx, &n) == 1) q += n;
        while (put ? sscanf(q, "%lf%n", &x, &n) == 1 : sscanf(q, "%ld%n", &idx, &n) == 1) {
          q += n;
          if (idx < 0) break;
          EEL_F *g = __NSEEL_RAMAllocGMEM((EEL_F ***)&gram, (unsigned int)idx);
          if (put) { *g = (EEL_F)x; idx++; }
          else printf("gmem %ld = %.17g\n", idx, (double)*g);
        }
      }
      else if (!strcmp(cmd, "mem")) {
        char *q = line + strlen(cmd);
        long idx;
        int n;
        while (sscanf(q, "%ld%n", &idx, &n) == 1) {
          q += n;
          int valid = 0;
          EEL_F *p = idx >= 0 ? NSEEL_VM_getramptr(vm, (unsigned int)idx, &valid) : NULL;
          printf("mem %ld = %.17g\n", idx, p && valid > 0 ? (double)*p : 0.0);
        }
      }
      else if (!strcmp(cmd, "opens")) {
        printf("opens init %ld slider %ld block %ld sample %ld serialize %ld\n",
               host_opens[0], host_opens[1], host_opens[2], host_opens[3], host_opens[5]);
      }
      else if (!strcmp(cmd, "print")) {
        char *q = line + strlen(cmd);
        int n;
        while (sscanf(q, "%d", &n) == 1) {
          if (n >= 1 && n <= 256) printf("slider %d = %.6f\n", n, (double)*slv[n]);
          while (*q == ' ') q++;
          while (*q && *q != ' ') q++;
        }
      }
      else if (!strcmp(cmd, "run")) {
        sscanf(line, "%*s %ld", &a);
        if (!inited) {
          run_sec(h, 0);
          run_sec(h, 1);
          inited = 1;
        }
        long end = frame + a;
        while (frame < end) {
          long n = end - frame < block_len ? end - frame : block_len;
          block_start = frame;
          *v_sb = (EEL_F)n;
          *v_beat = beat_base + (double)(frame - beat_frame) * *v_tempo / (60.0 * srate);
          blockq.clear(); blockq_pos = 0;
          size_t k = 0;
          while (k < evq.size() && evq[k].t < frame + n) { blockq.push_back(evq[k]); k++; }
          evq.erase(evq.begin(), evq.begin() + k);
          run_sec(h, 2);
          if (!stride) stride = nch_dump > 0 ? nch_dump : 16;
          for (long s = 0; s < n; s++) {
            for (int ch = 0; ch < 16; ch++) *splv[ch] = 0;
            if (in_frames) {
              const double *x = &in[(size_t)(((frame + s) % in_frames) * in_ch)];
              for (long ch = 0; ch < in_ch; ch++) *splv[ch] = x[ch];
            }
            run_sec(h, 3);
            for (int ch = 0; ch < stride; ch++) out.push_back((double)*splv[ch]);
          }
          frame += n;
          if (!trace.empty()) {
            printf("trace %ld", frame);
            for (size_t k = 0; k < trace.size(); k++) printf(" %.17g", (double)*slv[trace[k]]);
            printf("\n");
          }
        }
      }
      (void)arg;
    }
    line = e ? e + 1 : NULL;
  }
  if (dump_path[0] && nch_dump > 0 && stride > 0) {
    FILE *df = fopen(dump_path, "wb");
    if (df) {
      size_t frames = out.size() / (size_t)stride;
      for (size_t f = 0; f < frames; f++)
        fwrite(&out[f * stride], sizeof(double), (size_t)(nch_dump < stride ? nch_dump : stride), df);
      fclose(df);
    }
  }
  printf("ok frames %ld renvoyes %d\n", frame, (int)sent.size());
  return 0;
}
