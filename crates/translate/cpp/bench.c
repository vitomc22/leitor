/* bt_bench <dir-modelo> <workers> <arquivo-texto: um parágrafo por linha> */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include "shim.h"

static double now(void) { struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); return t.tv_sec + t.tv_nsec / 1e9; }

int main(int argc, char **argv) {
  if (argc < 4) { fprintf(stderr, "uso: %s dir workers texto\n", argv[0]); return 2; }
  const char *d = argv[1];
  const char *ws = getenv("WS") ? getenv("WS") : "128";
  const char *mb = getenv("MB") ? getenv("MB") : "1024";
  const char *gp = getenv("GP") ? getenv("GP") : "int8shiftAlphaAll";
  char cfg[4096];
  snprintf(cfg, sizeof cfg,
           "models: [%s/model.enpt.intgemm.alphas.bin]\n"
           "vocabs: [%s/vocab.enpt.spm, %s/vocab.enpt.spm]\n"
           "shortlist: [%s/lex.50.50.enpt.s2t.bin, false]\n"
           "beam-size: 1\nnormalize: 1.0\nword-penalty: 0\nmax-length-break: 128\n"
           "mini-batch-words: %s\nworkspace: %s\nmax-length-factor: 2.0\nskip-cost: true\n"
           "cpu-threads: 0\nquiet: true\nquiet-translation: true\ngemm-precision: %s\n",
           d, d, d, d, mb, ws, gp);
  double t0 = now();
  char *err = NULL;
  bt_engine *e = bt_new(cfg, atoi(argv[2]), &err);
  if (!e) { fprintf(stderr, "load: %s\n", err); return 1; }
  double t1 = now();
  FILE *f = fopen(argv[3], "r");
  if (!f) { perror("texto"); return 1; }
  char *lines[4096]; size_t n = 0; char buf[65536]; long words = 0;
  while (n < 4096 && fgets(buf, sizeof buf, f)) {
    size_t l = strlen(buf); while (l && (buf[l-1]=='\n'||buf[l-1]=='\r')) buf[--l] = 0;
    if (!l) continue;
    lines[n++] = strdup(buf);
    int inw = 0; for (char *p = buf; *p; p++) { if (*p == ' ') inw = 0; else if (!inw) { inw = 1; words++; } }
  }
  char **out = calloc(n, sizeof(char *));
  double t2 = now();
  if (bt_translate(e, (const char *const *)lines, n, out, &err)) { fprintf(stderr, "translate: %s\n", err); return 1; }
  double t3 = now();
  for (size_t i = 0; i < n && i < 3; i++) printf("EN: %s\nPT: %s\n\n", lines[i], out[i]);
  long hwm = 0; { FILE *st = fopen("/proc/self/status", "r"); char l[256]; while (st && fgets(l, sizeof l, st)) if (!strncmp(l, "VmHWM:", 6)) hwm = atol(l + 6); if (st) fclose(st); }
  printf("{\"hwm_kb\":%ld,", hwm);
  printf("\"load_ms\":%.0f,\"paragraphs\":%zu,\"words\":%ld,\"translate_ms\":%.0f,\"words_per_s\":%.1f}\n",
         (t1 - t0) * 1e3, n, words, (t3 - t2) * 1e3, words / (t3 - t2));
  for (size_t i = 0; i < n; i++) bt_free_string(out[i]);
  bt_free(e);
  return 0;
}
