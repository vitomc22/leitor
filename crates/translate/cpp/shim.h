/* API C mínima sobre o bergamot-translator. */
#pragma once
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct bt_engine bt_engine;
/* config_yaml: configuração Marian (YAML) com caminhos absolutos. Em erro devolve NULL e *err (liberar com bt_free_string). */
bt_engine *bt_new(const char *config_yaml, int workers, char **err);
/* Traduz n textos. out[i] recebe string alocada (liberar com bt_free_string). Retorna 0 em sucesso. */
int bt_translate(bt_engine *e, const char *const *in, size_t n, char **out, char **err);
void bt_free_string(char *s);
void bt_free(bt_engine *e);
#ifdef __cplusplus
}
#endif
