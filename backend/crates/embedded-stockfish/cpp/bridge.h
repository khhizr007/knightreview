// The C interface between Rust and the Stockfish built into the app (src/lib.rs is its other
// side). Stockfish is compiled once per instruction set ("variant"), each copy in a namespace of
// its own; every variant exports the same three functions under its own prefix.

#ifndef KR_SF_BRIDGE_H
#define KR_SF_BRIDGE_H

#include <cstddef>
#include <mutex>

extern "C" {

// Receives one line the engine prints, without the line break. `line` is valid for the call
// only. It is called from the thread that sent the command and from the engine's search thread.
typedef void (*kr_sf_line_fn)(void* ctx, const char* line, size_t len);

// The networks every engine loads (common.cpp). Set once, before the first engine is made; the
// bytes must stay valid for the life of the process.
void kr_sf_set_networks(const unsigned char* big, size_t big_len, const unsigned char* small,
                        size_t small_len);
}

// Serializes the commands that reset Stockfish's process-wide tablebase state ("ucinewgame",
// "setoption"), which engines in one process share.
std::mutex& kr_sf_shared_state_mutex();

#endif
