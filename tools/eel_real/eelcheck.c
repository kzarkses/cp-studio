// eelcheck -- un JSFX compile et joue par le VRAI EEL2 (WDL de Cockos).
//
// POURQUOI CE FICHIER EXISTE
// ⚠⚠ `Tools/eel2.py` est un interprete ECRIT ICI : il croit ce qu'on lui a
// appris. Il acceptait l'ecriture scientifique (`1e-20`), que le vrai EEL2
// refuse -- et vingt-six effets maison ont passe tous leurs harnais pour ne
// rien faire dans REAPER, ou un JSFX qui ne compile pas laisse passer le son
// intact (2026-10-06). Ce programme pose la question au compilateur de REAPER
// lui-meme : celui de WDL, que REAPER embarque.
//
// usage : eelcheck <fichier.jsfx> [options]
//   --srate N        frequence (44100)
//   --seconds S      duree jouee (1)
//   --dump FICHIER   ecrit la sortie (double L, double R par echantillon)
//   nom=valeur       pose une variable (un curseur) avant @init
//
// Il compile @init, @slider, @block, @sample comme REAPER (les fonctions de
// @init visibles partout), fournit des fonctions d'hote INERTES (midirecv rend
// zero, midisend ne fait rien, slider(n) et spl(n) lisent les variables), puis
// joue un signal FIXE -- celui que `Tools/jsfx_real_test.py` rejoue dans
// eel2.py pour comparer, echantillon par echantillon :
//   L = 0,5 sin(2 pi 220 n / fs) + 0,2 sin(2 pi 1375 n / fs),  R = 0,9 L
// en blocs de 512, tempo 120, transport en lecture, beat_position = n / fs * 2.
// LES CHAINES ET LES FICHIERS (2026-10-10) : celles de WDL (eel_strings.h) et
// les fonctions de fichier d'un JSFX, ecrites dans eelhost.h -- le Sound Gen
// charge un sample. Compile en C++ (/TP), a cause de eel_strings.h. @serialize
// est COMPILE (sa syntaxe est jugee) mais pas joue.
//
// ⚠⚠ @gfx EST JUGE AUSSI, ET `import` EST SUIVI (2026-10-25). Une erreur dans
// @gfx -- une faute de frappe dans un nom de fonction, un argument de moins --
// fait refuser le JSFX ENTIER par REAPER, qui laisse alors passer le son
// intact : exactement le defaut des vingt-six effets muets, par une autre
// porte. @gfx etait saute ici. Il est compile (pas joue : il n'y a pas
// d'ecran) contre les fonctions graphiques de WDL, recopiees de `eel_lice.h`
// avec leur nombre d'arguments -- c'est le code que REAPER embarque pour le
// @gfx d'un JSFX. Un `import` du prologue est lu dans le dossier du fichier,
// comme REAPER : son @init se compile et tourne AVANT celui du fichier (ses
// fonctions y sont visibles), et ses autres sections servent quand le fichier
// n'a pas les siennes. Un import introuvable est une ERREUR : REAPER ne
// chargerait pas l'effet non plus.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <math.h>
#include "ns-eel.h"
#include "eelhost.h"

// Defini dans nseel-compiler.c, declare seulement par eel_import.h.
// Compile en C++ : ce que le code C d'EEL2 appelle garde une liaison C.
extern "C" {
void NSEEL_HOSTSTUB_EnterMutex(void) {}
void NSEEL_HOSTSTUB_LeaveMutex(void) {}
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

// Les sections d'UN source : le fichier juge, ou un fichier qu'il importe.
typedef struct {
  char *sec[6]; int secline[6]; size_t seccap[6], seclen[6];
  char imports[8][260]; int nimp;
} Src;
static Src mainsrc, impsrc[8];
static int nimpsrc = 0;

typedef struct { char name[64]; double def; int index; } Sl;
static Sl sl[256]; static int nsl = 0;
static EEL_F *slv[257];         // par numero de curseur, 1..256
static EEL_F *splv[64];

static void secadd(Src *S, int i, const char *s, size_t n) {
  if (S->seclen[i] + n + 2 >= S->seccap[i]) {
    S->seccap[i] = (S->seccap[i] + n + 2) * 2;
    S->sec[i] = (char *)realloc(S->sec[i], S->seccap[i]);
  }
  memcpy(S->sec[i] + S->seclen[i], s, n); S->seclen[i] += n;
  S->sec[i][S->seclen[i]++] = '\n'; S->sec[i][S->seclen[i]] = 0;
}

static void secopen(Src *S, int i) {
  if (!S->sec[i]) {
    S->seccap[i] = 1 << 16; S->sec[i] = (char *)malloc(S->seccap[i]);
    S->sec[i][0] = 0; S->seclen[i] = 0;
  }
}

// `sliders` : relever les curseurs (le fichier juge seulement ; un fichier
// importe n'en declare pas chez nous).
static void parse(char *src, Src *S, int sliders) {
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
        if (L > n && !strncmp(p + 1, secnames[i], n) &&
            (L == n + 1 || p[1 + n] == ' ' || p[1 + n] == '\t')) {
          cur = i; S->secline[i] = line; handled = 1;
          secopen(S, i);
          // `@gfx 560 420` : la taille demandee, pas du code.
          if (i == 4) secadd(S, i, "", 0);
          else secadd(S, i, p + 1 + n, L - 1 - n);
          break;
        }
        if (L == n + 1 && !strncmp(p + 1, secnames[i], n)) {
          cur = i; S->secline[i] = line; handled = 1;
          secopen(S, i);
          secadd(S, i, "", 0);
          break;
        }
      }
    }
    if (!handled) {
      if (cur < 0) {
        char buf[1024]; size_t c = L < 1023 ? L : 1023; memcpy(buf, p, c); buf[c] = 0;
        int n; char *colon;
        if (!strncmp(buf, "import", 6) && (buf[6] == ' ' || buf[6] == '\t')) {
          char *nm = buf + 7;
          while (*nm == ' ' || *nm == '\t') nm++;
          size_t k = strlen(nm);
          while (k && (nm[k - 1] == ' ' || nm[k - 1] == '\t')) nm[--k] = 0;
          if (k && S->nimp < 8) { strncpy(S->imports[S->nimp], nm, 259); S->imports[S->nimp][259] = 0; S->nimp++; }
        } else if (sliders && sscanf(buf, "slider%d:", &n) == 1 && n >= 1 && n <= 256 && (colon = strchr(buf, ':'))) {
          char *s = colon + 1; char name[64] = {0}; double def = 0;
          char *eq = strchr(s, '='); char *lt = strchr(s, '<');
          if (eq && (!lt || eq < lt)) {
            size_t k = (size_t)(eq - s); if (k > 63) k = 63;
            memcpy(name, s, k); name[k] = 0; def = atof(eq + 1);
          } else { sprintf(name, "slider%d", n); def = atof(s); }
          if (nsl < 256) { strcpy(sl[nsl].name, name); sl[nsl].def = def; sl[nsl].index = n; nsl++; }
        }
      } else if (cur < 6) {
        secadd(S, cur, p, L);
      }
    }
    line++;
    if (!e) break;
    p = e + 1;
  }
}

// --- les fonctions de l'hote, INERTES -------------------------------------
static EEL_F NSEEL_CGEN_CALL f_zero(void *o, INT_PTR np, EEL_F **a) { (void)o; (void)np; (void)a; return 0; }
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

// LES FONCTIONS GRAPHIQUES D'UN JSFX, recopiees de WDL/eel2/eel_lice.h
// (`eel_lice_register`) : memes noms, memes nombres d'arguments. `exact` = la
// forme `retptr`/`retval`/`exparms` de WDL, qui refuse un argument de plus ou de
// moins ; sinon c'est un MINIMUM (`varparm`). Toutes inertes : on juge la
// compilation, il n'y a rien a dessiner.
static void gfx_register(void) {
  static const struct { const char *name; int np; int exact; } G[] = {
    { "gfx_lineto", 2, 0 },        // 2 ou 3 (le troisieme : l'anticrenelage)
    { "gfx_rectto", 2, 1 },
    { "gfx_rect", 4, 0 },
    { "gfx_line", 4, 0 },
    { "gfx_gradrect", 8, 0 },
    { "gfx_muladdrect", 7, 0 },
    { "gfx_deltablit", 9, 0 },
    { "gfx_transformblit", 8, 1 },
    { "gfx_circle", 3, 0 },
    { "gfx_triangle", 6, 0 },
    { "gfx_roundrect", 5, 0 },
    { "gfx_arc", 5, 0 },
    { "gfx_blurto", 2, 1 },
    { "gfx_showmenu", 1, 1 },
    { "gfx_setcursor", 1, 0 },
    { "gfx_drawnumber", 2, 1 },
    { "gfx_drawchar", 1, 1 },
    { "gfx_drawstr", 1, 0 },
    { "gfx_measurestr", 3, 1 },
    { "gfx_measurechar", 3, 1 },
    { "gfx_printf", 1, 0 },
    { "gfx_setpixel", 3, 1 },
    { "gfx_getpixel", 3, 1 },
    { "gfx_getimgdim", 3, 1 },
    { "gfx_setimgdim", 3, 1 },
    { "gfx_loadimg", 2, 1 },
    { "gfx_blitext", 3, 1 },
    { "gfx_blit", 1, 0 },
    { "gfx_setfont", 1, 0 },
    { "gfx_getfont", 1, 0 },
    { "gfx_set", 1, 0 },
    { "gfx_getdropfile", 1, 0 },
    { "gfx_getsyscol", 0, 0 },
    { "gfx_getchar", 1, 0 },
  };
  for (size_t i = 0; i < sizeof(G) / sizeof(G[0]); i++)
    NSEEL_addfunc_varparm_ex(G[i].name, G[i].np, G[i].exact, NSEEL_PProc_THIS,
                             &f_zero, NSEEL_ADDFUNC_DESTINATION);
}

// Le dossier d'un chemin (avec son separateur final), ou "".
static void dirof(const char *path, char *out, size_t cap) {
  const char *s1 = strrchr(path, '/'), *s2 = strrchr(path, '\\');
  const char *s = s1 > s2 ? s1 : s2;
  size_t n = s ? (size_t)(s - path + 1) : 0;
  if (n >= cap) n = cap - 1;
  memcpy(out, path, n); out[n] = 0;
}

int main(int argc, char **argv) {
  if (argc < 2) { printf("usage: eelcheck file.jsfx [--srate N] [--seconds S] [--dump F] [nom=val]\n"); return 2; }
  double srate = 44100, seconds = 1; const char *dump = NULL;
  char *src = readall(argv[1]);
  if (!src) { printf("ERREUR lecture impossible : %s\n", argv[1]); return 2; }
  parse(src, &mainsrc, 1);
  {
    char dir[1024]; dirof(argv[1], dir, sizeof(dir));
    for (int k = 0; k < mainsrc.nimp && nimpsrc < 8; k++) {
      char ip[1400]; snprintf(ip, sizeof(ip), "%s%s", dir, mainsrc.imports[k]);
      char *isrc = readall(ip);
      if (!isrc) { printf("ERREUR import introuvable : %s\n", mainsrc.imports[k]); return 1; }
      parse(isrc, &impsrc[nimpsrc++], 0);
    }
  }
  NSEEL_init();
  host_register();
  gfx_register();
  NSEEL_addfunc_varparm("midirecv", 4, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("midisend", 3, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("midisend_buf", 3, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("midirecv_buf", 3, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("midisyx", 2, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_retptr("slider", 1, NSEEL_PProc_THIS, &f_slider);
  NSEEL_addfunc_retptr("spl", 1, NSEEL_PProc_THIS, &f_spl);
  NSEEL_addfunc_varparm("slider_automate", 1, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("sliderchange", 1, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("slider_show", 1, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("slider_next_chg", 2, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("get_host_numchan", 0, NSEEL_PProc_THIS, &f_zero);
  NSEEL_addfunc_varparm("export_buffer_to_project", 5, NSEEL_PProc_THIS, &f_zero);

  NSEEL_VMCTX vm = NSEEL_VM_alloc();
  static HostCtx host;
  NSEEL_VM_SetCustomFuncThis(vm, &host);
  NSEEL_VM_setramsize(vm, 32 * 1024 * 1024);
  host_vm(&host, vm);
  void *gram = NULL;
  NSEEL_VM_SetGRAM(vm, &gram);

  EEL_F *v_srate = NSEEL_VM_regvar(vm, "srate");
  EEL_F *v_sb = NSEEL_VM_regvar(vm, "samplesblock");
  EEL_F *v_tempo = NSEEL_VM_regvar(vm, "tempo");
  EEL_F *v_ps = NSEEL_VM_regvar(vm, "play_state");
  EEL_F *v_bp = NSEEL_VM_regvar(vm, "beat_position");
  EEL_F *v_pp = NSEEL_VM_regvar(vm, "play_position");
  EEL_F *v_tn = NSEEL_VM_regvar(vm, "ts_num");
  EEL_F *v_td = NSEEL_VM_regvar(vm, "ts_denom");
  EEL_F *v_nc = NSEEL_VM_regvar(vm, "num_ch");
  for (int c = 0; c < 64; c++) { char nm[16]; sprintf(nm, "spl%d", c); splv[c] = NSEEL_VM_regvar(vm, nm); }
  for (int i = 0; i < nsl; i++) {
    EEL_F *v = NSEEL_VM_regvar(vm, sl[i].name);
    *v = sl[i].def; slv[sl[i].index] = v;
    char nm[16]; sprintf(nm, "slider%d", sl[i].index);
    if (strcmp(nm, sl[i].name)) { /* le nom remplace sliderN, comme REAPER */ }
  }
  for (int a = 2; a < argc; a++) {
    if (!strcmp(argv[a], "--srate") && a + 1 < argc) { srate = atof(argv[++a]); continue; }
    if (!strcmp(argv[a], "--seconds") && a + 1 < argc) { seconds = atof(argv[++a]); continue; }
    if (!strcmp(argv[a], "--dump") && a + 1 < argc) { dump = argv[++a]; continue; }
    char *eq = strchr(argv[a], '=');
    if (!eq) continue;
    *eq = 0;
    EEL_F *v = NSEEL_VM_regvar(vm, argv[a]); *v = atof(eq + 1);
  }
  *v_srate = srate; *v_sb = 512; *v_tempo = 120; *v_ps = 1; *v_bp = 0; *v_pp = 0;
  *v_tn = 4; *v_td = 4; *v_nc = 2;

  // Les @init importes d'abord, dans l'ordre des `import` : leurs fonctions
  // sont alors visibles dans tout ce qui suit (COMMONFUNCS), comme dans REAPER.
  NSEEL_CODEHANDLE hi[8] = {0}; int bad = 0;
  for (int k = 0; k < nimpsrc; k++) {
    if (!impsrc[k].sec[0]) continue;
    hi[k] = NSEEL_code_compile_ex(vm, impsrc[k].sec[0], impsrc[k].secline[0],
                                  NSEEL_CODE_COMPILE_FLAG_COMMONFUNCS);
    if (!hi[k]) {
      char *er = NSEEL_code_getcodeerror(vm);
      printf("ERREUR @init de %s : %s\n", mainsrc.imports[k], er ? er : "?");
      bad = 1;
    }
  }
  if (bad) return 1;
  // Une section absente du fichier se prend chez le premier import qui l'a.
  char *usec[6]; int uline[6];
  for (int i = 0; i < 6; i++) {
    usec[i] = mainsrc.sec[i]; uline[i] = mainsrc.secline[i];
    if (i != 0 && !usec[i]) {
      for (int k = 0; k < nimpsrc; k++)
        if (impsrc[k].sec[i]) { usec[i] = impsrc[k].sec[i]; uline[i] = impsrc[k].secline[i]; break; }
    }
  }
  NSEEL_CODEHANDLE h[6] = {0};
  for (int i = 0; i < 6; i++) {
    if (!usec[i]) continue;               // @gfx COMPRIS : compile, jamais joue
    h[i] = NSEEL_code_compile_ex(vm, usec[i], uline[i], NSEEL_CODE_COMPILE_FLAG_COMMONFUNCS);
    if (!h[i]) {
      char *er = NSEEL_code_getcodeerror(vm);
      printf("ERREUR @%s : %s\n", secnames[i], er ? er : "?");
      bad = 1;
    }
  }
  if (bad) return 1;
  host_after_compile(&host, vm);

  FILE *df = dump ? fopen(dump, "wb") : NULL;
  for (int k = 0; k < nimpsrc; k++) if (hi[k]) NSEEL_code_execute(hi[k]);
  if (h[0]) NSEEL_code_execute(h[0]);
  if (h[1]) NSEEL_code_execute(h[1]);
  int N = (int)(srate * seconds);
  double sumi = 0, sumo = 0, sumd = 0, pk = 0; int nanc = 0, M = 0;
  const double tw = 2 * 3.14159265358979323846;
  for (int n = 0; n < N; n++) {
    if ((n % 512) == 0) {
      int b = (N - n) < 512 ? (N - n) : 512;
      *v_sb = b; *v_bp = n / srate * 2.0; *v_pp = n / srate;
      if (h[2]) NSEEL_code_execute(h[2]);
    }
    double x = 0.5 * sin(tw * 220.0 * n / srate) + 0.2 * sin(tw * 1375.0 * n / srate);
    *splv[0] = x; *splv[1] = x * 0.9;
    if (h[3]) NSEEL_code_execute(h[3]);
    double y0 = *splv[0], y1 = *splv[1];
    if (df) { fwrite(&y0, sizeof(double), 1, df); fwrite(&y1, sizeof(double), 1, df); }
    if (y0 != y0 || y1 != y1) nanc++;
    if (n >= N / 2) {
      sumi += x * x; sumo += y0 * y0; sumd += (y0 - x) * (y0 - x);
      if (fabs(y0) > pk) pk = fabs(y0);
      M++;
    }
  }
  if (df) fclose(df);
  if (M < 1) M = 1;
  printf("ok entree %.4f sortie %.4f ecart %.4f crete %.3f nan %d\n",
         sqrt(sumi / M), sqrt(sumo / M), sqrt(sumd / M), pk, nanc);
  return 0;
}
