// SPDX-License-Identifier: GPL-3.0-only
// Disposable Linux Xvfb UI capture; no personal desktop is accessed.
#include <X11/Xlib.h>
#include <X11/Xutil.h>
#include <X11/extensions/XTest.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static Window find_window(Display *d, Window w, const char *title, unsigned depth) {
    if(depth>8) return 0;
    char *name=NULL; XWindowAttributes a;
    if(XFetchName(d,w,&name)&&name){
        int found=strcmp(title,name)==0&&XGetWindowAttributes(d,w,&a)&&a.map_state==IsViewable;
        XFree(name);
        if(found) return w;
    }
    Window root,parent,*children=NULL; unsigned n=0;
    if(!XQueryTree(d,w,&root,&parent,&children,&n))return 0;
    Window result=0;
    for(unsigned i=0;i<n&&!result;i++)result=find_window(d,children[i],title,depth+1);
    if(children)XFree(children);
    return result;
}
static unsigned char channel(unsigned long pixel,unsigned long mask){
    if(!mask)return 0;
    while(!(mask&1)){pixel>>=1;mask>>=1;}
    return (unsigned char)(((pixel&mask)*255+mask/2)/mask);
}
int main(int argc,char **argv){
    if(argc!=3&&argc!=5)return 2;
    Display *d=XOpenDisplay(NULL);if(!d)return 3;
    Window w=find_window(d,DefaultRootWindow(d),argv[1],0);
    if(!w){XCloseDisplay(d);return 4;}
    XWindowAttributes a;if(!XGetWindowAttributes(d,w,&a)||a.width<1||a.height<1||a.width>4096||a.height>4096){XCloseDisplay(d);return 5;}
    if(argc==5){
        int x=atoi(argv[3]),y=atoi(argv[4]),rx,ry;Window child;
        if(x<0||y<0||x>=a.width||y>=a.height||!XTranslateCoordinates(d,w,DefaultRootWindow(d),x,y,&rx,&ry,&child)){XCloseDisplay(d);return 6;}
        XTestFakeMotionEvent(d,-1,rx,ry,CurrentTime);
        XTestFakeButtonEvent(d,1,True,CurrentTime);
        XTestFakeButtonEvent(d,1,False,CurrentTime);
        XFlush(d);
        sleep(2);
    }
    XImage *im=XGetImage(d,w,0,0,a.width,a.height,AllPlanes,ZPixmap);
    if(!im){XCloseDisplay(d);return 7;}
    FILE *out=fopen(argv[2],"wb");
    if(!out){XDestroyImage(im);XCloseDisplay(d);return 8;}
    fprintf(out,"P6\n%d %d\n255\n",a.width,a.height);
    for(int y=0;y<a.height;y++)for(int x=0;x<a.width;x++){
        unsigned long pixel=XGetPixel(im,x,y);
        unsigned char rgb[3]={channel(pixel,im->red_mask),channel(pixel,im->green_mask),channel(pixel,im->blue_mask)};
        if(fwrite(rgb,1,3,out)!=3){fclose(out);XDestroyImage(im);XCloseDisplay(d);return 9;}
    }
    int result=fclose(out);
    XDestroyImage(im);XCloseDisplay(d);
    return result?10:0;
}
