#ifndef USEHID_H
#define USEHID_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque AgentHID handle. */
typedef struct UsehidAgent UsehidAgent;

/* Returns the C ABI version. This is not the Agent JSON contract version. */
uint32_t usehid_agent_abi_version(void);

/*
 * Creates an agent handle, or returns NULL on failure.
 *
 * A handle may be used for concurrent execute calls; execution is serialized
 * inside the library. The caller must not call close concurrently with any
 * other operation on the same handle. Close must be called exactly once, and
 * the handle must not be used afterwards. A NULL close is a no-op.
 */
UsehidAgent *usehid_agent_create(void);

/*
 * Executes one Agent v1 JSON request and returns its JSON response.
 *
 * The returned NUL-terminated UTF-8 string is owned by the library. Copy it
 * before releasing it with usehid_agent_string_free(). Each returned pointer
 * must be freed exactly once by the same library instance that allocated it.
 * NULL is returned for a NULL agent or an internal FFI failure. A NULL or
 * invalid UTF-8 request returns an invalid_json Agent response.
 *
 * A strictly valid {"action":"cancel","action_id":"..."} request is
 * process-local and signaled before waiting for the handle's execution mutex,
 * so another thread can cancel an active act on this same handle. Other calls
 * remain serialized. Cancellation is cooperative and does not interrupt an OS
 * call already in progress.
 */
char *usehid_agent_execute_json(UsehidAgent *agent, const char *json);

/* Frees a string returned by usehid_agent_execute_json(). NULL is a no-op. */
void usehid_agent_string_free(char *string);

/* Destroys an agent handle. See usehid_agent_create() for lifetime rules. */
void usehid_agent_close(UsehidAgent *agent);

#ifdef __cplusplus
}
#endif

#endif
