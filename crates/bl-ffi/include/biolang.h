/*
 * biolang.h: the BioLang engine's C interface, version 1.
 *
 * Values cross as JSON text in the wire format described in
 * crates/bl-ffi/README.md. Every function that returns `char *` returns a
 * string the caller frees with bl_string_free, once. Results are JSON:
 *
 *   {"ok": true,  "value": <wire value>, "output": "what was printed"}
 *   {"ok": false, "error": {"kind": "NameError", "message": "..."}, "output": "..."}
 *
 * A session is a number, not a pointer: a closed or unknown session is an
 * error, never a crash. Each session's interpreter runs on a thread of its
 * own with a large stack; a session may be called from any thread, and calls
 * to one session take turns.
 */
#ifndef BIOLANG_H
#define BIOLANG_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The engine's version, e.g. "1.8.0". Static: do not free. */
const char *bl_version(void);

/* The version of this interface and its wire format: 1. */
uint32_t bl_interface_version(void);

/* Opens a session; 0 if it could not be opened. */
uint64_t bl_session_open(void);

/*
 * Closes a session: 0 when it was open, -1 when there was none. A call
 * running on it from another thread is interrupted and returns an
 * "Interrupted" error; this waits for it to return before closing.
 */
int32_t bl_session_close(uint64_t session);

/* Called with what a session prints, as it is printed. */
typedef void (*bl_output_fn)(void *context, const char *text);

/*
 * Sends what the session prints to `callback` as it is printed; with a null
 * callback, it comes back in each result's "output" (the default). The
 * callback runs on the session's engine thread, during a call, while the
 * caller waits; it must not call back into the session. `context` must stay
 * valid while the callback is set. Once this function or bl_session_close
 * returns, the old callback is not called again, even by a call still
 * running, so the caller may free it. 0, or -1 for no session.
 */
int32_t bl_session_set_output(uint64_t session, bl_output_fn callback, void *context);

/*
 * Asks the session's running call to stop, from any thread: the call fails
 * with kind "Interrupted" at its next statement or function call, and the
 * session stays usable. Does nothing when no call is running. 0, or -1 for
 * no session.
 */
int32_t bl_session_interrupt(uint64_t session);

/* Runs BioLang source; the value is the last expression's. */
char *bl_eval(uint64_t session, const char *source);

/* Calls a function by name: a builtin or one the session defined. `arguments`
 * is a JSON array of wire values.
 *
 * A function of a package the engine carries (such as `apis`, the database
 * clients) is called by name after importing the package under a name, once
 * a session; the other SDKs' package methods use the private name __bl_apis,
 * which keeps a session's own variables apart:
 *
 *   bl_eval(s, "import \"apis\" as __bl_apis");
 *   bl_call(s, "__bl_apis.ncbi_gene", "[\"TP53\"]");
 *
 * A parameter with a default (ncbi_gene's max = 10) may be left off the end
 * of `arguments`. A new session, or one opened after a close, imports again.
 * The apis functions that were builtins before 1.10 also answer to their
 * plain names, for compatibility (bl_call(s, "ncbi_gene", ...): the engine
 * loads the package on first use); the import is the documented form. */
char *bl_call(uint64_t session, const char *name, const char *arguments);

/* Registers a package bundle, a package given whole as JSON:
 *
 *   {"schema": 1, "name": "pgx", "version": "0.3.0", "biolang": ">=1.10.0",
 *    "capabilities": [], "modules": {"pgx": "<mod.bl>", "pgx/src/x": "..."}}
 *
 * The session then imports it by name (bl_eval(s, "import \"pgx\" as p")),
 * and its code runs with only the capabilities it declares. Registering the
 * same name again replaces the package. The result's value is its name. */
char *bl_register_package(uint64_t session, const char *bundle);

/* A session variable's value. */
char *bl_get(uint64_t session, const char *name);

/* Defines a session variable from a wire value. */
char *bl_set(uint64_t session, const char *name, const char *value);

/*
 * A value with no plain wire form (a Variant, an Interval, a Stream, a
 * function...) comes out as {"$handle": n, "type": ..., "text": ...,
 * "fields": {...}}: the session keeps the value, and {"$handle": n} sent back
 * in a call or set is that value. Handles last until released here or until
 * the session closes. 0, or -1 when there is no such session or handle.
 */
int32_t bl_handle_release(uint64_t session, uint64_t handle);

/* Frees a string returned above. Null is ignored. */
void bl_string_free(char *text);

#ifdef __cplusplus
}
#endif

#endif /* BIOLANG_H */
