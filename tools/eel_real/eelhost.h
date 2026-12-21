// eelhost.h -- LES CHAINES ET LES FICHIERS D'UN JSFX, pour le vrai EEL2.
//
// POURQUOI CE FICHIER EXISTE (2026-10-10)
// Le Sound Gen charge un SAMPLE : un chemin ne passe a `file_open` que par une
// chaine, et le fichier se lit par `file_riff` / `file_avail` / `file_mem`.
// eelcheck refusait tout source qui contenait une chaine (code 3, « non pris en
// charge ») et eelchain ne compilait pas : le generateur entier serait sorti du
// juge au moment ou il gagnait sa partie la plus risquee. Les chaines sont
// celles de WDL (`eel_strings.h`, le code que REAPER embarque) ; les fichiers
// sont ceux d'un JSFX, recrits ici sur un lecteur de .wav (PCM 8/16/24/32,
// flottant 32/64, WAVE_FORMAT_EXTENSIBLE compris) -- ce que `Tools/eel2.py`
// lit de son cote, pour comparer echantillon par echantillon.
//
// Usage : un `HostCtx` en PREMIER champ de l'objet passe a
// `NSEEL_VM_SetCustomFuncThis` (c'est le `opaque` des fonctions de chaines),
// `host_register()` une fois apres NSEEL_init, `host_vm(ctx, vm)` par machine,
// et `host_after_compile(ctx, vm)` apres chaque compilation.
#ifndef CP_EELHOST_H
#define CP_EELHOST_H

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

// Defini dans nseel-compiler.c (C), declare seulement par eel_import.h : il
// faut le voir AVANT eel_strings.h, qui s'en sert pour s'enregistrer.
struct _compileContext;
extern "C" void *NSEEL_PProc_THIS(void *data, int data_size, struct _compileContext *ctx);

// Les listes et tableaux de WDL, que eel_strings.h suppose deja vus (eelscript.h
// les inclut avant lui).
#include "wdltypes.h"
#include "ptrlist.h"
#include "assocarray.h"
#include "wdlstring.h"

class eel_string_context_state;

struct HostFile {
  double *data;   // echantillons entrelaces, -1..1
  long n;         // combien
  long pos;       // le prochain a lire
  int nch;
  double sr;
  int open;
  // Un fichier TEXTE (2026-11-29, la boite aux lettres du Sampler) :
  // `file_text` le met en mode texte, `file_string` en lit une ligne.
  char *text;
  long tlen, tpos;
};

// L'ETAT DE L'EFFET (@serialize, 2026-12-21) : le fichier 0. En ecriture,
// file_var / file_mem ajoutent au flux et file_avail(0) rend -1 ; en
// lecture, ils reprennent le flux dans l'ordre et file_avail(0) rend ce qui
// reste. eelrun le sauve et le relit (`save`, `load`).
struct HostSer {
  int mode;       // 0 aucun, 1 ecriture, 2 lecture
  double *buf;
  long n, cap, pos;
};
static HostSer host_ser = { 0, NULL, 0, 0, 0 };

static void host_ser_push(double v) {
  if (host_ser.n >= host_ser.cap) {
    host_ser.cap = host_ser.cap ? host_ser.cap * 2 : 4096;
    host_ser.buf = (double *)realloc(host_ser.buf, sizeof(double) * (size_t)host_ser.cap);
  }
  host_ser.buf[host_ser.n++] = v;
}

// LES FICHIERS OUVERTS PAR SECTION (2026-12-21) : la section qui tourne
// (0 @init, 1 @slider, 2 @block, 3 @sample, 5 @serialize ; -1 aucune) et le
// compte des `file_open` de chacune. Le fil audio de REAPER joue @block et
// @sample : un test y exige zero.
static int host_section = -1;
static long host_opens[8] = { 0 };

// Les chemins relatifs, comme REAPER : le dossier de l'effet, puis Data/.
static char host_fxdir[1024] = "";
static char host_datadir[1024] = "";

#define HOST_MAXFILES 16

// COMPLET AVANT eel_strings.h : ses fonctions deferencent `opaque`.
struct HostCtx {
  eel_string_context_state *str;
  NSEEL_VMCTX vm;
  HostFile files[HOST_MAXFILES];
};

#define EEL_STRING_GET_CONTEXT_POINTER(opaque) (((HostCtx *)(opaque))->str)
#include "eel_strings.h"

static unsigned short rd16(const unsigned char *p) { return (unsigned short)(p[0] | (p[1] << 8)); }
static unsigned int rd32(const unsigned char *p) {
  return (unsigned int)p[0] | ((unsigned int)p[1] << 8) | ((unsigned int)p[2] << 16) | ((unsigned int)p[3] << 24);
}

// Un .wav en memoire : 1 si lu, 0 sinon.
static int host_read_wav(const char *path, HostFile *f) {
  FILE *fp = fopen(path, "rb");
  if (!fp) return 0;
  fseek(fp, 0, SEEK_END); long sz = ftell(fp); fseek(fp, 0, SEEK_SET);
  if (sz < 12) { fclose(fp); return 0; }
  unsigned char *b = (unsigned char *)malloc((size_t)sz);
  if (!b || fread(b, 1, (size_t)sz, fp) != (size_t)sz) { fclose(fp); free(b); return 0; }
  fclose(fp);
  if (memcmp(b, "RIFF", 4) || memcmp(b + 8, "WAVE", 4)) { free(b); return 0; }
  long i = 12; int tag = 0, nch = 0, bits = 0; unsigned int sr = 0;
  const unsigned char *data = NULL; long dlen = 0;
  while (i + 8 <= sz) {
    unsigned int csz = rd32(b + i + 4);
    const unsigned char *body = b + i + 8;
    if (!memcmp(b + i, "fmt ", 4) && csz >= 16) {
      tag = rd16(body); nch = rd16(body + 2); sr = rd32(body + 4); bits = rd16(body + 14);
      if (tag == 0xFFFE && csz >= 26) tag = rd16(body + 24);
    } else if (!memcmp(b + i, "data", 4)) {
      data = body; dlen = (long)csz;
      if (i + 8 + dlen > sz) dlen = sz - i - 8;
    }
    i += 8 + (long)csz + (csz & 1);
  }
  if (!data || nch < 1 || !sr) { free(b); return 0; }
  int bps = bits / 8;
  if (bps < 1) { free(b); return 0; }
  long n = dlen / bps;
  double *out = (double *)malloc(sizeof(double) * (size_t)(n > 0 ? n : 1));
  for (long k = 0; k < n; k++) {
    const unsigned char *p = data + k * bps;
    double v = 0;
    if (tag == 3 && bits == 32) { float x; memcpy(&x, p, 4); v = x; }
    else if (tag == 3 && bits == 64) { double x; memcpy(&x, p, 8); v = x; }
    else if (tag == 1 && bits == 16) { short x; memcpy(&x, p, 2); v = x / 32768.0; }
    else if (tag == 1 && bits == 24) {
      int x = p[0] | (p[1] << 8) | (p[2] << 16);
      if (x & 0x800000) x -= 0x1000000;
      v = x / 8388608.0;
    }
    else if (tag == 1 && bits == 32) { int x; memcpy(&x, p, 4); v = x / 2147483648.0; }
    else if (tag == 1 && bits == 8) { v = (p[0] - 128) / 128.0; }
    else { free(out); free(b); return 0; }
    out[k] = v;
  }
  free(b);
  f->data = out; f->n = n; f->pos = 0; f->nch = nch; f->sr = (double)sr; f->open = 1;
  return 1;
}

// Un fichier .txt en memoire : 1 si lu.
static int host_read_text(const char *path, HostFile *f) {
  FILE *fp = fopen(path, "rb");
  if (!fp) return 0;
  fseek(fp, 0, SEEK_END); long sz = ftell(fp); fseek(fp, 0, SEEK_SET);
  char *b = (char *)malloc((size_t)sz + 1);
  if (!b || fread(b, 1, (size_t)sz, fp) != (size_t)sz) { fclose(fp); free(b); return 0; }
  fclose(fp);
  b[sz] = 0;
  memset(f, 0, sizeof(*f));
  f->text = b; f->tlen = sz; f->tpos = 0; f->open = 1;
  return 1;
}

static int host_is_abs(const char *p) {
  return p[0] == '/' || p[0] == 92 || (p[0] && p[1] == ':');
}

static int host_ends_txt(const char *p) {
  size_t n = strlen(p);
  return n > 4 && (!_stricmp(p + n - 4, ".txt") || !_stricmp(p + n - 4, ".ini"));
}

// Ouvre `path` (absolu, ou relatif : dossier de l'effet puis Data/).
static int host_open_any(const char *path, HostFile *f) {
  char full[2048];
  const char *cands[3]; int nc = 0;
  if (host_is_abs(path)) cands[nc++] = path;
  else {
    snprintf(full, sizeof(full), "%s%s", host_fxdir, path);
    static char full2[2048];
    snprintf(full2, sizeof(full2), "%s%s", host_datadir, path);
    cands[nc++] = full; cands[nc++] = full2;
  }
  for (int k = 0; k < nc; k++) {
    if (host_ends_txt(cands[k]) ? host_read_text(cands[k], f) : host_read_wav(cands[k], f)) return 1;
  }
  return 0;
}

static HostFile *host_file(void *o, EEL_F h) {
  HostCtx *c = (HostCtx *)o;
  int k = (int)(h + 0.5);
  if (!c || k < 1 || k >= HOST_MAXFILES || !c->files[k].open) return NULL;
  return &c->files[k];
}

static EEL_F NSEEL_CGEN_CALL h_file_open(void *o, INT_PTR np, EEL_F **a) {
  (void)np;
  HostCtx *c = (HostCtx *)o;
  if (!c) return -1;
  if (host_section >= 0 && host_section < 8) host_opens[host_section]++;
  const char *path = c->str->GetStringForIndex(*a[0], NULL, false);
  if (!path || !*path) return -1;
  for (int k = 1; k < HOST_MAXFILES; k++) {
    if (!c->files[k].open) {
      if (!host_open_any(path, &c->files[k])) return -1;
      return (EEL_F)k;
    }
  }
  return -1;
}

static EEL_F NSEEL_CGEN_CALL h_file_close(void *o, INT_PTR np, EEL_F **a) {
  (void)np;
  HostFile *f = host_file(o, *a[0]);
  if (f) { free(f->data); free(f->text); memset(f, 0, sizeof(*f)); }
  return 0;
}

static EEL_F NSEEL_CGEN_CALL h_file_avail(void *o, INT_PTR np, EEL_F **a) {
  (void)np;
  if ((int)(*a[0] + 0.5) == 0 && host_ser.mode) {
    return host_ser.mode == 1 ? -1 : (EEL_F)(host_ser.n - host_ser.pos);
  }
  HostFile *f = host_file(o, *a[0]);
  if (f && f->text) return f->tpos < f->tlen ? 1 : 0;
  return f ? (EEL_F)(f->n - f->pos) : 0;
}

static EEL_F NSEEL_CGEN_CALL h_file_riff(void *o, INT_PTR np, EEL_F **a) {
  HostFile *f = host_file(o, *a[0]);
  if (np >= 2) *a[1] = f ? (EEL_F)f->nch : 0;
  if (np >= 3) *a[2] = f ? (EEL_F)f->sr : 0;
  return 0;
}

static EEL_F NSEEL_CGEN_CALL h_file_var(void *o, INT_PTR np, EEL_F **a) {
  if ((int)(*a[0] + 0.5) == 0 && host_ser.mode && np >= 2) {
    if (host_ser.mode == 1) host_ser_push(*a[1]);
    else if (host_ser.pos < host_ser.n) *a[1] = host_ser.buf[host_ser.pos++];
    return *a[1];
  }
  HostFile *f = host_file(o, *a[0]);
  if (np >= 2 && f && f->pos < f->n) *a[1] = f->data[f->pos++];
  return np >= 2 ? *a[1] : 0;
}

// file_mem : les echantillons vont dans la memoire de la machine, par blocs
// contigus (NSEEL_VM_getramptr ne rend qu'un morceau a la fois).
static EEL_F NSEEL_CGEN_CALL h_file_mem(void *o, INT_PTR np, EEL_F **a) {
  (void)np;
  HostCtx *c = (HostCtx *)o;
  if ((int)(*a[0] + 0.5) == 0 && host_ser.mode && c) {
    long want = (long)(*a[2]);
    unsigned int offs = (unsigned int)(*a[1] + 0.00001);
    long done = 0;
    if (host_ser.mode == 2 && want > host_ser.n - host_ser.pos) want = host_ser.n - host_ser.pos;
    while (done < want) {
      int valid = 0;
      EEL_F *p = NSEEL_VM_getramptr(c->vm, offs + (unsigned int)done, &valid);
      if (!p || valid < 1) break;
      long k = want - done;
      if (k > valid) k = valid;
      for (long j = 0; j < k; j++) {
        if (host_ser.mode == 1) host_ser_push(p[j]);
        else p[j] = host_ser.buf[host_ser.pos++];
      }
      done += k;
    }
    return (EEL_F)done;
  }
  HostFile *f = host_file(o, *a[0]);
  if (!f || !c) return 0;
  long want = (long)(*a[2]);
  if (want <= 0) return 0;
  if (want > f->n - f->pos) want = f->n - f->pos;
  unsigned int offs = (unsigned int)(*a[1] + 0.00001);
  long done = 0;
  while (done < want) {
    int valid = 0;
    EEL_F *p = NSEEL_VM_getramptr(c->vm, offs + (unsigned int)done, &valid);
    if (!p || valid < 1) break;
    long k = want - done;
    if (k > valid) k = valid;
    for (long j = 0; j < k; j++) p[j] = f->data[f->pos + done + j];
    done += k;
  }
  f->pos += done;
  return (EEL_F)done;
}

// file_text : un fichier texte passe en mode texte (vrai), sinon faux.
static EEL_F NSEEL_CGEN_CALL h_file_text(void *o, INT_PTR np, EEL_F **a) {
  (void)np;
  HostFile *f = host_file(o, *a[0]);
  return (f && f->text) ? 1 : 0;
}

// file_string : la ligne suivante d'un fichier texte, sans son saut de ligne.
static EEL_F NSEEL_CGEN_CALL h_file_string(void *o, INT_PTR np, EEL_F **a) {
  HostCtx *c = (HostCtx *)o;
  HostFile *f = host_file(o, *a[0]);
  if (!c || !f || !f->text || np < 2) return 0;
  long s = f->tpos, e = s;
  while (e < f->tlen && f->text[e] != 10) e++;
  long n = e - s;
  if (n > 0 && f->text[s + n - 1] == 13) n--;
  f->tpos = e < f->tlen ? e + 1 : e;
  WDL_FastString *fs = NULL;
  c->str->GetStringForIndex(*a[1], &fs, true);
  if (fs) fs->SetRaw(f->text + s, (int)n);
  return (EEL_F)n;
}

static void host_register(void) {
  NSEEL_addfunc_varparm("file_text", 1, NSEEL_PProc_THIS, &h_file_text);
  NSEEL_addfunc_varparm("file_string", 2, NSEEL_PProc_THIS, &h_file_string);
  EEL_string_register();
  NSEEL_addfunc_varparm("file_open", 1, NSEEL_PProc_THIS, &h_file_open);
  NSEEL_addfunc_varparm("file_close", 1, NSEEL_PProc_THIS, &h_file_close);
  NSEEL_addfunc_varparm("file_avail", 1, NSEEL_PProc_THIS, &h_file_avail);
  NSEEL_addfunc_varparm("file_riff", 3, NSEEL_PProc_THIS, &h_file_riff);
  NSEEL_addfunc_varparm("file_var", 2, NSEEL_PProc_THIS, &h_file_var);
  NSEEL_addfunc_varparm("file_mem", 3, NSEEL_PProc_THIS, &h_file_mem);
}

static void host_vm(HostCtx *c, NSEEL_VMCTX vm) {
  memset(c->files, 0, sizeof(c->files));
  c->vm = vm;
  c->str = new eel_string_context_state;
  eel_string_initvm(vm);
}

static void host_after_compile(HostCtx *c, NSEEL_VMCTX vm) {
  c->str->update_named_vars(vm);
}

#endif
