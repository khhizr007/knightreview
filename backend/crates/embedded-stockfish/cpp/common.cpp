// What every Stockfish variant in the app shares: the networks' bytes and one lock.

#include "bridge.h"

extern "C" {

// Read by each variant's network.cpp in place of the networks Stockfish normally embeds
// (build.rs rewrites its INCBIN lines to these names).
const unsigned char* kr_sf_net_big_data   = nullptr;
unsigned int         kr_sf_net_big_size   = 0;
const unsigned char* kr_sf_net_small_data = nullptr;
unsigned int         kr_sf_net_small_size = 0;

void kr_sf_set_networks(const unsigned char* big, size_t big_len, const unsigned char* small,
                        size_t small_len) {
    kr_sf_net_big_data   = big;
    kr_sf_net_big_size   = static_cast<unsigned int>(big_len);
    kr_sf_net_small_data = small;
    kr_sf_net_small_size = static_cast<unsigned int>(small_len);
}
}

std::mutex& kr_sf_shared_state_mutex() {
    static std::mutex m;
    return m;
}
