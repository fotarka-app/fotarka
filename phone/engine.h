// The engine, written in Rust: source/engine/phone/src/inside.rs says what each of these does.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
int32_t fotarka_do(const char *mode, const char *source, const char *folder, uint32_t threads, bool trust, char *to, size_t room);
uint64_t fotarka_progress(void);
void fotarka_stop(void);
