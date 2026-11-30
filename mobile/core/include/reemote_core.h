// Interface C du cœur Rust de Reemote (implémentation : mobile/core/src/ffi.rs).
#ifndef REEMOTE_CORE_H
#define REEMOTE_CORE_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct TcSession TcSession;

// Connexion bloquante (à appeler hors du fil principal).
// Fournir `password`, ou bien `salt` (16 octets) + `key` (32 octets) mémorisés.
// `wake_mac` (facultatif) : allume d'abord l'ordinateur puis attend son démarrage.
// Échec : NULL, *err_kind = 1 (mot de passe refusé) ou 2 (autre), message dans err_buf.
TcSession *tc_connect(const char *address, const char *password, const uint8_t *salt,
                      const uint8_t *key, const char *wake_mac, int32_t *err_kind,
                      char *err_buf, size_t err_len);
void tc_cancel_connect(void);
void tc_status(char *buf, size_t len);
void tc_credential(const TcSession *s, uint8_t *out48);

int32_t tc_frame_size(const TcSession *s, int32_t *w, int32_t *h);
int32_t tc_copy_frame(const TcSession *s, uint8_t *rgba, size_t len);

// Écrans de l'hôte : écrit « version\nactif\nnom1\nnom2… » (version 0 = rien reçu).
int32_t tc_monitors(const TcSession *s, char *buf, size_t len);
int32_t tc_select_monitor(const TcSession *s, uint8_t index);

int32_t tc_mouse_move(const TcSession *s, uint32_t x, uint32_t y);
int32_t tc_mouse_button(const TcSession *s, uint8_t button, bool down);
int32_t tc_click(const TcSession *s, uint8_t button);
int32_t tc_scroll(const TcSession *s, int32_t dy);
int32_t tc_text(const TcSession *s, const char *text);
int32_t tc_key(const TcSession *s, uint8_t mods, uint32_t special, uint32_t ch);
void tc_close(TcSession *s);

// 0 = éteint ou injoignable, 1 = allumé, 2 = allumé mais déjà contrôlé (bloquant, ~2 s).
int32_t tc_probe(const char *address);

int32_t tc_wake(const char *mac, const char *address, char *err_buf, size_t err_len);

#endif
