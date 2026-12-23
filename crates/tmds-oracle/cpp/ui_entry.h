// What the entry points of the three parts of the M7 glue share (ui_text.cpp, ui_pictures.cpp, ui_sound.cpp). Written for
// tmds-oracle; not game code.
#ifndef TMDS_UI_ENTRY_H
#define TMDS_UI_ENTRY_H

#include <stdexcept>
#include <string>

namespace tmds_ui {

extern std::string g_fault;  // ui_sound.cpp

// An input this oracle does not give to game code. Says nothing about what the game does with it.
struct Refused : std::runtime_error {
    explicit Refused(const std::string& why) : std::runtime_error(why) {}
};

inline void notReached(const char* what) { throw std::runtime_error(std::string("not part of the oracle: ") + what); }

}  // namespace tmds_ui

// An entry between these two returns 0 on success, 1 on a fault, 3 when it refuses its input (tmds_ui_fault says why), and
// 2 out of order. It catches every C++ exception; the other entries are noexcept. So none ever unwinds into Rust.
#define TMDS_ENTRY_BEGIN      \
    tmds_ui::g_fault.clear(); \
    try {
#define TMDS_ENTRY_END                         \
    return 0;                                  \
    }                                          \
    catch (const tmds_ui::Refused& e) {        \
        tmds_ui::g_fault = e.what();           \
        return 3;                              \
    }                                          \
    catch (const std::exception& e) {          \
        tmds_ui::g_fault = e.what();           \
        return 1;                              \
    }                                          \
    catch (...) {                              \
        tmds_ui::g_fault = "C++ exception";    \
        return 1;                              \
    }

#endif
