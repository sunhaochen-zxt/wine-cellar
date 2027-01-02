// SPDX-License-Identifier: GPL-3.0-only
#pragma once
// Minimal host fixture for the actual patched text_input.cpp. Graphics and
// Android-only state omitted; server resources and wire events are real.
#include <algorithm>
#include <cstdint>
#include <functional>
#include <mutex>
#include <string>
#include <vector>
#include <wayland-server.h>
struct Surface { wl_resource* resource; };
struct TextInput {
    wl_resource* resource=nullptr;
    Surface* focus=nullptr;
    bool enabled=false, pending_enabled=false;
    uint32_t serial=0;
};
struct Seat {
    struct { Surface* focus=nullptr; } kbd;
    std::vector<TextInput> text_inputs;
    uint64_t ime_epoch=0;
};
struct State {
    std::mutex scene_mutex;
    Seat seat;
    wl_display* display=nullptr;
    wl_global* g_text_input=nullptr;
    bool ime_active=false;
};
struct CompositorHandle;
void post_to_dispatch(State*,std::function<void()>);
