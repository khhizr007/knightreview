// One Stockfish engine inside the app, driven by UCI commands.
//
// The review code talks to engines over UCI, as it does to the server's Stockfish processes. This
// file is the in-process end of that conversation: it runs the commands the review code sends
// (uci, isready, setoption, ucinewgame, position, go, stop, quit) on a Stockfish::Engine, and prints
// what Stockfish's own uci.cpp prints for them, line for line, through a callback instead of
// standard output. Each Engine has its own threads, hash and networks, so several can search at
// once.
//
// build.rs compiles this file once per variant with -DStockfish=<namespace> and
// -DKR_SF_VARIANT=<prefix>, so each variant's functions are kr_sf_<variant>_create and so on.

#include <cstddef>
#include <memory>
#include <mutex>
#include <optional>
#include <sstream>
#include <string>
#include <string_view>
#include <vector>

#include "bitboard.h"
#include "engine.h"
#include "misc.h"
#include "position.h"
#include "score.h"
#include "search.h"
#include "uci.h"

#include "bridge.h"

#define KR_CAT_(a, b) a##b
#define KR_CAT(a, b) KR_CAT_(a, b)
#define KR_EXPORT(name) KR_CAT(KR_SF_VARIANT, name)

namespace {

using namespace Stockfish;

constexpr auto StartFEN = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

std::once_flag initialized;

class Handle {
   public:
    Handle(kr_sf_line_fn emit, void* ctx) :
        emit_(emit),
        ctx_(ctx) {
        // UCIEngine's constructor and listeners, printing to `emit` (uci.cpp).
        engine_.get_options().add_info_listener([this](const std::optional<std::string>& str) {
            if (str.has_value())
                info_string(*str);
        });
        engine_.set_on_iter([this](const Engine::InfoIter& i) { on_iter(i); });
        engine_.set_on_update_no_moves([this](const Engine::InfoShort& i) { on_update_no_moves(i); });
        engine_.set_on_update_full([this](const Engine::InfoFull& i) {
            on_update_full(i, engine_.get_options()["UCI_ShowWDL"]);
        });
        engine_.set_on_bestmove(
          [this](std::string_view bm, std::string_view p) { on_bestmove(bm, p); });
        engine_.set_on_verify_networks([this](std::string_view s) { info_string(s); });
    }

    // UCIEngine::loop for one command line.
    void command(const std::string& cmd) {
        std::istringstream is(cmd);
        std::string        token;
        is >> std::skipws >> token;

        if (token == "quit" || token == "stop")
            engine_.stop();
        else if (token == "ponderhit")
            engine_.set_ponderhit(false);
        else if (token == "uci")
        {
            print("id name " + engine_info(true));
            print("uciok");
        }
        else if (token == "setoption")
        {
            std::lock_guard<std::mutex> lock(kr_sf_shared_state_mutex());
            engine_.wait_for_search_finished();
            engine_.get_options().setoption(is);
        }
        else if (token == "go")
        {
            Search::LimitsType limits = UCIEngine::parse_limits(is);
            if (!limits.perft)
                engine_.go(limits);
        }
        else if (token == "position")
            position(is);
        else if (token == "ucinewgame")
        {
            std::lock_guard<std::mutex> lock(kr_sf_shared_state_mutex());
            engine_.search_clear();
        }
        else if (token == "isready")
            print("readyok");
        else if (!token.empty() && token[0] != '#')
            print("Unknown command: '" + cmd + "'. Type help for more information.");
    }

    void stop_and_wait() {
        engine_.stop();
        engine_.wait_for_search_finished();
    }

   private:
    // One callback per line, as standard output would split it ("id name ..." is two lines).
    void print(const std::string& text) {
        std::string_view rest(text);
        for (;;)
        {
            const auto end = rest.find('\n');
            const auto line = rest.substr(0, end);
            emit_(ctx_, line.data(), line.size());
            if (end == std::string_view::npos)
                break;
            rest.remove_prefix(end + 1);
        }
    }

    void info_string(std::string_view str) {
        for (auto& line : split(str, "\n"))
            if (!is_whitespace(line))
                print("info string " + std::string(line));
    }

    void position(std::istringstream& is) {
        std::string token, fen;

        is >> token;

        if (token == "startpos")
        {
            fen = StartFEN;
            is >> token;  // Consume the "moves" token, if any
        }
        else if (token == "fen")
            while (is >> token && token != "moves")
                fen += token + " ";
        else
            return;

        std::vector<std::string> moves;
        while (is >> token)
            moves.push_back(token);

        engine_.set_position(fen, moves);
    }

    void on_update_no_moves(const Engine::InfoShort& info) {
        std::stringstream ss;
        ss << "info depth " << info.depth << " score " << UCIEngine::format_score(info.score);
        print(ss.str());
    }

    void on_update_full(const Engine::InfoFull& info, bool showWDL) {
        std::stringstream ss;

        ss << "info";
        ss << " depth " << info.depth                            //
           << " seldepth " << info.selDepth                      //
           << " multipv " << info.multiPV                        //
           << " score " << UCIEngine::format_score(info.score);  //

        if (!info.bound.empty())
            ss << " " << info.bound;

        if (showWDL)
            ss << " wdl " << info.wdl;

        ss << " nodes " << info.nodes        //
           << " nps " << info.nps            //
           << " hashfull " << info.hashfull  //
           << " tbhits " << info.tbHits      //
           << " time " << info.timeMs        //
           << " pv " << info.pv;             //

        print(ss.str());
    }

    void on_iter(const Engine::InfoIter& info) {
        std::stringstream ss;

        ss << "info";
        ss << " depth " << info.depth                     //
           << " currmove " << info.currmove               //
           << " currmovenumber " << info.currmovenumber;  //

        print(ss.str());
    }

    void on_bestmove(std::string_view bestmove, std::string_view ponder) {
        std::string line = "bestmove " + std::string(bestmove);
        if (!ponder.empty())
            line += " ponder " + std::string(ponder);
        print(line);
    }

    kr_sf_line_fn emit_;
    void*         ctx_;
    // Last, so that it is destroyed first: its destructor waits for the search, whose listeners
    // use the fields above.
    Engine engine_;
};

}  // namespace

extern "C" {

// A new engine with the networks given to kr_sf_set_networks, which must have been called.
void* KR_EXPORT(_create)(kr_sf_line_fn emit, void* ctx) {
    std::call_once(initialized, [] {
        Bitboards::init();
        Position::init();
    });
    return new Handle(emit, ctx);
}

// Runs one UCI command (`len` bytes, no line break). "go" returns at once; the search reports
// through the callback from its own thread.
void KR_EXPORT(_command)(void* handle, const char* cmd, size_t len) {
    static_cast<Handle*>(handle)->command(std::string(cmd, len));
}

// Stops any search, waits for it, and frees the engine. No callback is made after it returns.
void KR_EXPORT(_destroy)(void* handle) {
    auto* h = static_cast<Handle*>(handle);
    h->stop_and_wait();
    delete h;
}
}
