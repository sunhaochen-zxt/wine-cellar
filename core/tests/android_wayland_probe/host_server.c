// SPDX-License-Identifier: GPL-3.0-only
// Host protocol fixture only, not Piperella's Android EGL renderer.
#include <wayland-server.h>
#include "xdg-shell-protocol.h"
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

struct state {
    struct wl_display *display;
    struct wl_resource *pending;
    struct wl_resource *frame;
    struct wl_resource *xdg;
    struct wl_resource *top;
    unsigned frames;
    bool configured, acked;
};
static struct state s;
static void destroy(struct wl_client *c,struct wl_resource *r){(void)c;wl_resource_destroy(r);}
static void attach(struct wl_client *c,struct wl_resource *r,struct wl_resource *buffer,int32_t x,int32_t y){
    (void)c;(void)r;(void)x;(void)y;s.pending=buffer;
}
static void damage(struct wl_client *c,struct wl_resource *r,int32_t x,int32_t y,int32_t w,int32_t h){(void)c;(void)r;(void)x;(void)y;(void)w;(void)h;}
static void frame(struct wl_client *c,struct wl_resource *r,uint32_t id){
    (void)r;s.frame=wl_resource_create(c,&wl_callback_interface,1,id);
}
static void commit(struct wl_client *c,struct wl_resource *r){
    (void)c;
    if(!s.configured&&s.xdg&&s.top){
        struct wl_array states;wl_array_init(&states);
        xdg_toplevel_send_configure(s.top,640,360,&states);
        xdg_surface_send_configure(s.xdg,wl_display_next_serial(s.display));
        wl_array_release(&states);s.configured=true;return;
    }
    if(!s.pending)return;
    struct wl_shm_buffer *buf=wl_shm_buffer_get(s.pending);
    if(!s.acked||!buf||wl_shm_buffer_get_width(buf)!=640||wl_shm_buffer_get_height(buf)!=360||
        wl_shm_buffer_get_stride(buf)!=2560||wl_shm_buffer_get_format(buf)!=WL_SHM_FORMAT_ARGB8888){
        wl_resource_post_error(r,0,"invalid test buffer");return;
    }
    static const uint32_t colors[]={0xffe53935,0xff43a047,0xff1e88e5,0xffffc107};
    wl_shm_buffer_begin_access(buf);
    uint32_t *pixels=wl_shm_buffer_get_data(buf);
    bool valid=pixels[10*640+10]==colors[s.frames%4]&&pixels[10*640+200]==colors[(s.frames+1)%4];
    wl_shm_buffer_end_access(buf);
    if(!valid){wl_resource_post_error(r,0,"unexpected pixel values");return;}
    s.frames++;
    printf("HOST_PIXELS=PASS #%u\n",s.frames);fflush(stdout);
    wl_buffer_send_release(s.pending);s.pending=NULL;
    if(s.frame){wl_callback_send_done(s.frame,s.frames);wl_resource_destroy(s.frame);s.frame=NULL;}
}
static const struct wl_surface_interface surface_impl={.destroy=destroy,.attach=attach,.damage=damage,.frame=frame,.commit=commit};
static void create_surface(struct wl_client *c,struct wl_resource *r,uint32_t id){
    (void)r;struct wl_resource *surface=wl_resource_create(c,&wl_surface_interface,1,id);
    wl_resource_set_implementation(surface,&surface_impl,NULL,NULL);
}
static const struct wl_compositor_interface comp_impl={.create_surface=create_surface};
static void bind_comp(struct wl_client *c,void *data,uint32_t version,uint32_t id){
    (void)data;(void)version;struct wl_resource *r=wl_resource_create(c,&wl_compositor_interface,1,id);
    wl_resource_set_implementation(r,&comp_impl,NULL,NULL);
}
static void title(struct wl_client *c,struct wl_resource *r,const char *str){(void)c;(void)r;(void)str;}
static const struct xdg_toplevel_interface top_impl={.destroy=destroy,.set_title=title,.set_app_id=title};
static void get_top(struct wl_client *c,struct wl_resource *r,uint32_t id){
    (void)r;s.top=wl_resource_create(c,&xdg_toplevel_interface,1,id);
    wl_resource_set_implementation(s.top,&top_impl,NULL,NULL);
}
static void ack(struct wl_client *c,struct wl_resource *r,uint32_t serial){(void)c;(void)r;(void)serial;s.acked=true;}
static const struct xdg_surface_interface xdg_impl={.destroy=destroy,.get_toplevel=get_top,.ack_configure=ack};
static void get_xdg(struct wl_client *c,struct wl_resource *r,uint32_t id,struct wl_resource *surface){
    (void)r;(void)surface;s.xdg=wl_resource_create(c,&xdg_surface_interface,1,id);
    wl_resource_set_implementation(s.xdg,&xdg_impl,NULL,NULL);
}
static void pong(struct wl_client *c,struct wl_resource *r,uint32_t serial){(void)c;(void)r;(void)serial;}
static const struct xdg_wm_base_interface wm_impl={.destroy=destroy,.get_xdg_surface=get_xdg,.pong=pong};
static void bind_wm(struct wl_client *c,void *data,uint32_t version,uint32_t id){
    (void)data;(void)version;struct wl_resource *r=wl_resource_create(c,&xdg_wm_base_interface,1,id);
    wl_resource_set_implementation(r,&wm_impl,NULL,NULL);
}
int main(int argc,char **argv){
    if(argc!=2)return 2;
    s.display=wl_display_create();if(!s.display)return 2;
    if(wl_display_init_shm(s.display)||!wl_global_create(s.display,&wl_compositor_interface,1,NULL,bind_comp)
        ||!wl_global_create(s.display,&xdg_wm_base_interface,1,NULL,bind_wm)
        ||!wl_client_create(s.display,atoi(argv[1])))return 3;
    printf("HOST_SOCKET=READY\n");fflush(stdout);wl_display_run(s.display);
    wl_display_destroy_clients(s.display);wl_display_destroy(s.display);return 0;
}
