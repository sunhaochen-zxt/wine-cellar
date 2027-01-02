// SPDX-License-Identifier: GPL-3.0-only
// Real external Wayland client: xdg-shell + wl_shm, no EGL or GPU client.
#include <wayland-client.h>
#include "xdg-shell-client-protocol.h"
#include <errno.h>
#include <poll.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

enum { W = 640, H = 360, N = 2, BYTES = W * H * 4 };
struct slot { struct wl_buffer *buffer; uint32_t *pixels; bool busy; };
struct app {
    struct wl_display *display;
    struct wl_compositor *compositor;
    struct wl_shm *shm;
    struct xdg_wm_base *wm;
    struct wl_surface *surface;
    struct xdg_surface *xdg;
    struct xdg_toplevel *top;
    struct wl_callback *frame;
    struct slot slots[N];
    uint32_t *map;
    bool configured, pending, closed;
    unsigned number;
};
static void ping(void *data, struct xdg_wm_base *base, uint32_t serial) {
    (void)data; xdg_wm_base_pong(base, serial);
}
static const struct xdg_wm_base_listener wm_listener = {.ping=ping};
static void global(void *data,struct wl_registry *registry,uint32_t name,const char *interface,uint32_t version) {
    struct app *a=data;
    if(!strcmp(interface,"wl_compositor")) a->compositor=wl_registry_bind(registry,name,&wl_compositor_interface,version<4?version:4);
    else if(!strcmp(interface,"wl_shm")) a->shm=wl_registry_bind(registry,name,&wl_shm_interface,1);
    else if(!strcmp(interface,"xdg_wm_base")){
        a->wm=wl_registry_bind(registry,name,&xdg_wm_base_interface,1);
        xdg_wm_base_add_listener(a->wm,&wm_listener,a);
    }
}
static void global_remove(void *data,struct wl_registry *registry,uint32_t name){(void)data;(void)registry;(void)name;}
static const struct wl_registry_listener registry_listener={global,global_remove};
static void configure(void *data,struct xdg_surface *s,uint32_t serial){
    struct app *a=data;xdg_surface_ack_configure(s,serial);a->configured=true;a->pending=true;
}
static const struct xdg_surface_listener xdg_listener={configure};
static void top_configure(void *data,struct xdg_toplevel *top,int32_t w,int32_t h,struct wl_array *states){
    (void)data;(void)top;(void)w;(void)h;(void)states;
}
static void top_close(void *data,struct xdg_toplevel *top){(void)top;((struct app*)data)->closed=true;}
static const struct xdg_toplevel_listener top_listener={.configure=top_configure,.close=top_close};
static void release_buffer(void *data,struct wl_buffer *buffer){(void)buffer;((struct slot*)data)->busy=false;}
static const struct wl_buffer_listener buffer_listener={release_buffer};
static void frame_done(void *data,struct wl_callback *cb,uint32_t time){
    struct app *a=data;wl_callback_destroy(cb);a->frame=NULL;
    printf("WAYLAND_FRAME=PASS #%u callback=%u\n",a->number,time);
}
static const struct wl_callback_listener frame_listener={frame_done};
static bool buffers(struct app *a){
    int fd=memfd_create("wine-cellar-shm",MFD_CLOEXEC);
    if(fd<0||ftruncate(fd,N*BYTES)<0){if(fd>=0)close(fd);return false;}
    a->map=mmap(NULL,N*BYTES,PROT_READ|PROT_WRITE,MAP_SHARED,fd,0);
    if(a->map==MAP_FAILED){close(fd);return false;}
    struct wl_shm_pool *pool=wl_shm_create_pool(a->shm,fd,N*BYTES);
    if(!pool){close(fd);return false;}
    for(int i=0;i<N;i++){
        a->slots[i].pixels=a->map+i*(BYTES/4);
        a->slots[i].buffer=wl_shm_pool_create_buffer(pool,i*BYTES,W,H,W*4,WL_SHM_FORMAT_ARGB8888);
        if(!a->slots[i].buffer){wl_shm_pool_destroy(pool);close(fd);return false;}
        wl_buffer_add_listener(a->slots[i].buffer,&buffer_listener,&a->slots[i]);
    }
    wl_shm_pool_destroy(pool);close(fd);return true;
}
static void draw(struct app *a){
    if(!a->configured||!a->pending||a->frame)return;
    struct slot *slot=NULL;
    for(int i=0;i<N;i++)if(!a->slots[i].busy){slot=&a->slots[i];break;}
    if(!slot)return;
    a->number++;a->pending=false;
    for(int y=0;y<H;y++)for(int x=0;x<W;x++){
        int band=x/(W/4);
        static const uint32_t colors[]={0xffe53935,0xff43a047,0xff1e88e5,0xffffc107};
        uint32_t c=colors[(band+(a->number-1))%4];
        if(y>H/3&&y<2*H/3&&x>W/4&&x<3*W/4)c=((x/20+y/20)&1)?0xfffafafa:0xff202020;
        if(x<6||y<6||x>=W-6||y>=H-6)c=0xffffffff;
        slot->pixels[y*W+x]=c;
    }
    slot->busy=true;
    wl_surface_attach(a->surface,slot->buffer,0,0);
    wl_surface_damage(a->surface,0,0,W,H);
    a->frame=wl_surface_frame(a->surface);
    wl_callback_add_listener(a->frame,&frame_listener,a);
    wl_surface_commit(a->surface);
    printf("SHM_COMMIT=%u %dx%d\n",a->number,W,H);
}
int main(int argc,char **argv){
    setvbuf(stdout,NULL,_IONBF,0);
    struct app a={0};
#ifdef CELLAR_WAYLAND_HOST_FIXTURE
    // The cloud host forbids AF_UNIX bind; exercise the same protocol across
    // two processes with an inherited socketpair only in the host fixture.
    if(argc!=2)return 2;
    a.display=wl_display_connect_to_fd(atoi(argv[1]));
#else
    if(argc!=2||argv[1][0]!='/'){fprintf(stderr,"private socket required\n");return 2;}
    a.display=wl_display_connect(argv[1]);
#endif
    if(!a.display){perror("DISPLAY_CONNECT");return 3;}
    puts("DISPLAY_CONNECT=PASS");
    struct wl_registry *registry=wl_display_get_registry(a.display);
    wl_registry_add_listener(registry,&registry_listener,&a);
    if(wl_display_roundtrip(a.display)<0||!a.compositor||!a.shm||!a.wm){puts("GLOBALS=FAIL");return 4;}
    puts("GLOBALS=PASS compositor shm xdg-shell");
    if(!buffers(&a)){puts("SHM_ALLOC=FAIL");return 5;}
    a.surface=wl_compositor_create_surface(a.compositor);
    a.xdg=xdg_wm_base_get_xdg_surface(a.wm,a.surface);
    xdg_surface_add_listener(a.xdg,&xdg_listener,&a);
    a.top=xdg_surface_get_toplevel(a.xdg);
    xdg_toplevel_add_listener(a.top,&top_listener,&a);
    xdg_toplevel_set_title(a.top,"Wine Cellar color test");
    xdg_toplevel_set_app_id(a.top,"org.winecellar.waylandprobe");
    wl_surface_commit(a.surface);
    while(!a.closed){
        draw(&a);
        while(wl_display_prepare_read(a.display)!=0){
            if(wl_display_dispatch_pending(a.display)<0)goto fail;
            draw(&a);
        }
        int result=wl_display_flush(a.display);
        if(result<0&&errno!=EAGAIN){wl_display_cancel_read(a.display);goto fail;}
        struct pollfd fds[2]={{wl_display_get_fd(a.display),POLLIN|(result<0?POLLOUT:0),0},{STDIN_FILENO,POLLIN,0}};
        int n=poll(fds,2,-1);
        if(n<0){wl_display_cancel_read(a.display);if(errno==EINTR)continue;goto fail;}
        if(fds[0].revents&POLLIN){if(wl_display_read_events(a.display)<0)goto fail;}
        else wl_display_cancel_read(a.display);
        if(fds[0].revents&(POLLERR|POLLHUP|POLLNVAL))goto fail;
        if(wl_display_dispatch_pending(a.display)<0)goto fail;
        if(fds[1].revents&(POLLIN|POLLHUP)){
            char command[32];ssize_t len=read(STDIN_FILENO,command,sizeof command);
            if(len<=0)break;
            for(ssize_t i=0;i<len;i++)if(command[i]=='R')a.pending=true;
        }
    }
    wl_display_disconnect(a.display);
    munmap(a.map,N*BYTES);
    puts("CLIENT_CLOSED=PASS");
    return 0;
fail:
    fprintf(stderr,"WAYLAND_CLIENT_FAIL error=%d display=%d\n",errno,wl_display_get_error(a.display));
    wl_display_disconnect(a.display);
    munmap(a.map,N*BYTES);
    return 6;
}
