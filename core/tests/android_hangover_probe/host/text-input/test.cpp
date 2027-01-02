// SPDX-License-Identifier: GPL-3.0-only
// Directly invokes the actual server request handlers with independent real
// libwayland clients, verifying their wire events and deferred IME work.
#include "text_input.cpp"
#include <cassert>
#include <cerrno>
#include <cstring>
#include <iostream>
#include <sys/socket.h>
#include <unistd.h>

State* g_state=nullptr;
static std::vector<std::function<void()>> pending;
void post_to_dispatch(State*,std::function<void()> f){pending.push_back(std::move(f));}
extern "C" void droiddeck_jni_request_soft_keyboard(bool){}
static void drain(){auto q=std::move(pending);pending.clear();for(auto& f:q)f();}
struct Event { uint32_t object,opcode;std::vector<unsigned char> bytes; };
static uint32_t word(const std::vector<unsigned char>& v,size_t i){uint32_t n;assert(i+4<=v.size());std::memcpy(&n,v.data()+i,4);return n;}
static std::vector<Event> wire(State& st,int fd){
    wl_display_flush_clients(st.display);
    std::vector<unsigned char> raw;
    unsigned char b[8192];ssize_t n;
    while((n=recv(fd,b,sizeof(b),MSG_DONTWAIT))>0)raw.insert(raw.end(),b,b+n);
    assert(n==0||errno==EAGAIN||errno==EWOULDBLOCK);
    std::vector<Event> out;
    for(size_t at=0;at<raw.size();){
        auto obj=word(raw,at),hdr=word(raw,at+4),size=hdr>>16;
        assert(size>=8&&at+size<=raw.size());
        out.push_back({obj,hdr&65535,{raw.begin()+at+8,raw.begin()+at+size}});
        at+=size;
    }
    return out;
}
static void focus(State& st,Surface* s){
    std::lock_guard<std::mutex> l(st.scene_mutex);
    st.seat.kbd.focus=s;text_input_focus_changed(&st,s);
}
static void expect_focus(const std::vector<Event>& e,wl_resource* input,unsigned opcode,Surface& surface){
    assert(e.size()==1&&e[0].object==wl_resource_get_id(input)&&e[0].opcode==opcode);
    assert(word(e[0].bytes,0)==wl_resource_get_id(surface.resource));
}
static void expect_commit(const std::vector<Event>& e,wl_resource* input,const char* text,unsigned serial){
    assert(e.size()==2&&e[0].object==wl_resource_get_id(input)&&e[0].opcode==3&&e[1].opcode==5);
    assert(word(e[0].bytes,0)==strlen(text)+1);
    assert(std::strcmp(reinterpret_cast<const char*>(e[0].bytes.data()+4),text)==0);
    assert(word(e[1].bytes,0)==serial);
}
int main(){
    State st;g_state=&st;st.display=wl_display_create();assert(st.display);
    assert(text_input_globals_register(&st));
    int a[2],b[2];assert(socketpair(AF_UNIX,SOCK_STREAM,0,a)==0&&socketpair(AF_UNIX,SOCK_STREAM,0,b)==0);
    auto* ca=wl_client_create(st.display,a[0]);auto* cb=wl_client_create(st.display,b[0]);assert(ca&&cb);
    Surface sa{wl_resource_create(ca,&wl_surface_interface,1,0)},sb{wl_resource_create(cb,&wl_surface_interface,1,0)};
    auto* seata=wl_resource_create(ca,&wl_seat_interface,1,0);auto* seatb=wl_resource_create(cb,&wl_seat_interface,1,0);
    assert(sa.resource&&sb.resource&&seata&&seatb);
    // Late bind sees enter before any enable; another client's text input does not.
    focus(st,&sa);
    mgr_get_text_input(ca,nullptr,0,seata);auto* ta=st.seat.text_inputs.back().resource;
    mgr_get_text_input(cb,nullptr,0,seatb);auto* tb=st.seat.text_inputs.back().resource;
    expect_focus(wire(st,a[1]),ta,0,sa);assert(wire(st,b[1]).empty());
    auto* h=reinterpret_cast<CompositorHandle*>(&st);
    assert(!compositor_ime_commit_text_if_ready(h,"early"));
    ti_enable(ca,ta);assert(!compositor_ime_commit_text_if_ready(h,"uncommitted"));
    ti_commit(ca,ta);
    ti_enable(cb,tb);ti_commit(cb,tb); // cannot enable a nonfocused client
    assert(compositor_ime_commit_text_if_ready(h,u8"你好"));
    drain();expect_commit(wire(st,a[1]),ta,u8"你好",1);assert(wire(st,b[1]).empty());
    // A competing text input on the same seat cannot steal an enabled input.
    mgr_get_text_input(ca,nullptr,0,seata);auto* ta2=st.seat.text_inputs.back().resource;
    expect_focus(wire(st,a[1]),ta2,0,sa);
    ti_enable(ca,ta2);ti_commit(ca,ta2);
    assert(compositor_ime_commit_text_if_ready(h,u8"🍷"));
    drain();expect_commit(wire(st,a[1]),ta,u8"🍷",1);assert(wire(st,b[1]).empty());
    // Queue a composition, switch away, and ensure neither client receives it.
    uint64_t old_epoch=compositor_ime_focus_epoch(h);assert(old_epoch);
    assert(compositor_ime_commit_text_if_ready(h,"stale"));
    focus(st,&sb);
    auto ea=wire(st,a[1]);assert(ea.size()==2&&ea[0].opcode==1&&ea[1].opcode==1);
    expect_focus(wire(st,b[1]),tb,0,sb);
    ti_enable(cb,tb);ti_commit(cb,tb);
    assert(compositor_ime_commit_text_for_epoch(h,"stale-composition",old_epoch)==-1);drain();
    assert(wire(st,a[1]).empty()&&wire(st,b[1]).empty());
    assert(compositor_ime_commit_text_if_ready(h,"fresh"));drain();
    expect_commit(wire(st,b[1]),tb,"fresh",2);assert(wire(st,a[1]).empty());
    // Disable is buffered; commit invalidates prior queued text.
    ti_disable(cb,tb);assert(compositor_ime_commit_text_if_ready(h,"before-disable"));
    ti_commit(cb,tb);drain();assert(wire(st,b[1]).empty());
    assert(!compositor_ime_commit_text_if_ready(h,"disabled"));
    ti_enable(cb,tb);ti_commit(cb,tb);
    assert(compositor_ime_commit_text_if_ready(h,"before-destroy"));
    {std::lock_guard<std::mutex> l(st.scene_mutex);text_input_surface_destroyed(&st,&sb);st.seat.kbd.focus=nullptr;}
    wl_resource_destroy(sb.resource);drain();assert(wire(st,b[1]).empty());
    assert(!compositor_ime_commit_text_if_ready(h,"destroyed"));
    focus(st,&sa);ea=wire(st,a[1]);assert(ea.size()==2&&ea[0].opcode==0&&ea[1].opcode==0);
    ti_enable(ca,ta);ti_commit(ca,ta);
    assert(compositor_ime_commit_text_if_ready(h,"before-resource-destroy"));
    wl_resource_destroy(ta);drain();assert(wire(st,a[1]).empty());
    assert(!compositor_ime_commit_text_if_ready(h,"gone"));
    wl_display_destroy_clients(st.display);wl_display_destroy(st.display);
    close(a[1]);close(b[1]);
    std::cout<<"IME_TWO_CLIENT_WIRE=PASS enter-before-enable late-bind focus serial unicode exclusive-recipient stale-drop disable destruction\n";
}
